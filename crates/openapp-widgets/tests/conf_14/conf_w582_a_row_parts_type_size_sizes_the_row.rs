//! **A row part's type size sizes the row** (card `w5-82`, from the owner's
//! app work — a header band whose menu rows are styled through the row part).
//!
//! A typed part is an INPUT of the size of what it styles: measure and paint
//! read ONE resolved row style. A row host whose row part carries a type size
//! `S` while the cascade (the trigger) says `B ≠ S` must lay each row out for
//! `S` and paint its label at `S`.
//!
//! Observed per host, on the OPEN popup of a real mount: the laid-out row
//! height (each published row's AX rect), the painted label size (the
//! paragraph's shaping inputs, recorded into a `MockPainter` from the live
//! runtime) and where the label's INK sits in its row (the framebuffer — the
//! w3-06 cap-band reader: the label is `HX8`, cap-height glyphs only). The
//! expected row height is the rule's: the row type `S` × the density
//! (`openapp_style::defaults::row_pitch`, card `w3-24`).
//!
//! RED before the fix (the Menu family): the row was measured from the
//! cascade — `type_scale.small` scaled against the TRIGGER's 16 px body =
//! 14.86 px — while the part painted 13 px.
//!
//! # The rules (card `w5-82`)
//!
//! 1. **Measure and paint read ONE resolved row style.** A typed part is an
//!    input of the size of what it styles. A row host resolves its row type
//!    ONCE — the row part's size, else its named cascade step, under the
//!    reading scale (`typography::part_font_size`, the w5-65 door) — and its
//!    layout, its hit geometry and its paint (the band pitch AND the glyphs)
//!    all read that one value. A header band (SheetView's column-header height
//!    and row-header width) follows its resolved header type the same way.
//!    NOT covered: a grid TRACK (a SheetView cell row / column) — a grid track
//!    is data the model owns, so a cell part's type size does not size it.
//! 2. **A menu panel is its own typographic root; a picker's list inherits its
//!    trigger.** The in-canvas menus — MenuButton, SplitButton, the context
//!    menu, and a menu opened in a `menu_bar_group` (the in-canvas `MenuBar`
//!    is a paint-only title strip; a bar that OPENS menus is `menu_bar_group`
//!    around MenuButtons; native menus are outside this rule) — reset the
//!    cascade's type SIZE to the body of the theme in scope at the trigger:
//!    a trigger's own `font_size` does not reach their rows, while a scoped
//!    theme, the reading scale, the family, the weight and the inherited ink
//!    do. A row part still sizes them (rule 1). A picker's list (Dropdown,
//!    Combobox, FontPicker) shows the values its field shows, so it follows
//!    the field.
//! 3. **A size a door cannot honour is refused, loudly.** A highlighted row
//!    cannot change height on highlight, so a type size handed to a
//!    highlighted-row part is refused at the door, in every build (until the
//!    door takes a part kind with no type size — w3-21).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_a11y::AxRole;
use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::event::MouseButton;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, Theme, ThemeSpec};
use openapp_widget::{InkSurfaceStyle, Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{
    combobox, container, dropdown, menu, menu_bar_group, menu_button, sheet_view, split_button,
    text_field_bound, with_theme,
};

use crate::common::on_main;
use crate::style_support::overlay::{locate, overlay_cases, WIN};
use crate::style_support::roster::{framed, menu_def, with_type_scale_moved};

/// The row part's type size under test, and the trigger's (cascade) size.
const PART: f32 = 13.0;
const TRIGGER: f32 = 16.0;
/// A second part size, LARGER than stock, for the matrix.
const BIG: f32 = 18.0;

type Build = Rc<dyn Fn() -> Box<dyn Widget>>;

/// How a host's rows are reached.
#[derive(Clone, Copy)]
enum Open {
    /// In-tree rows (a bare `Menu`).
    None,
    /// A left click on the trigger's centre.
    Click,
    /// A right click (a field's context menu).
    RightClick,
    /// The SplitButton's trailing chevron (the roster's opener).
    Trailing,
}

/// (A picker's trigger shows its selected value; the fixtures select a value
/// OUTSIDE the measured labels, so only the list's rows are read.)
///
/// What an open host shows: its rows' laid-out rects, the painted label sizes
/// (px) and families of `labels`, and each row's label-ink centre offset from
/// the row's centre (device px, scale).
struct Rows {
    rects: Vec<Rect>,
    sizes: Vec<f32>,
    families: Vec<String>,
    centring: Vec<Option<f32>>,
    scale: f32,
}

fn hx8_def() -> MenuDef {
    MenuDef::new("File", vec![MenuItem::item("HX8", None, "u48.fixture.crates.openapp-widgets.tests.conf_7.conf_w582_a_row_parts_type_size_sizes_the_row.rs:110", openapp_signals::Event::new()), MenuItem::item("HX88", None, "u48.fixture.crates.openapp-widgets.tests.conf_7.conf_w582_a_row_parts_type_size_sizes_the_row.rs:110", openapp_signals::Event::new())])
}

fn mount(
    build: Build,
    cascade: impl Fn(openapp_widgets::Container) -> openapp_widgets::Container + 'static,
) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app =
        WidgetApp::new_once(move || WidgetApp::root(cascade(container().body(framed(build())))))
            .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    h
}

fn open(h: &mut HeadlessHarness<WidgetApp>, ty: &str, how: Open) {
    if matches!(how, Open::None) {
        return;
    }
    let r = locate(h, ty).unwrap_or_else(|| panic!("premise: the {ty} is laid out"));
    if matches!(how, Open::Trailing) {
        let opener = overlay_cases()
            .into_iter()
            .find(|c| c.name == "SplitButton")
            .expect("the roster's SplitButton opener")
            .open;
        opener(h, r);
        return;
    }
    let c = Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    );
    let b = if matches!(how, Open::RightClick) {
        MouseButton::Right
    } else {
        MouseButton::Left
    };
    {
        let __w606_receiver = &mut *(h);
        let __w606_position = c;
        let _ = __w606_receiver.dispatch_event(
            &openapp_platform::input_recipe::MouseMove::new(__w606_position).build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_receiver.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_receiver.tick();
            }
        };
    };
    {
        let __w606_h = &mut *(h);
        let __w606_pos = c;
        let __w606_button = b;
        let _ = __w606_h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: __w606_pos,
                button: __w606_button,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_h.tick();
            }
        };
    };
    {
        let __w606_h = &mut *(h);
        let __w606_pos = c;
        let __w606_button = b;
        let _ = __w606_h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: __w606_pos,
                button: __w606_button,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = __w606_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_h.tick();
            }
        };
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

fn rows(h: &mut HeadlessHarness<WidgetApp>, labels: &[&str]) -> Rows {
    let rects: Vec<Rect> = h
        .ax_hits()
        .iter()
        .filter(|a| matches!(a.node.role, AxRole::MenuItem | AxRole::ListBoxOption))
        .filter(|a| {
            a.announced_label
                .as_deref()
                .is_some_and(|l| labels.contains(&l))
        })
        .filter_map(|a| a.bounds)
        .collect();
    let (pw, ph) = h.physical_size();
    let scale = pw as f32 / WIN.width;
    let rgba = h.framebuffer_rgba();
    let px = |x: usize, y: usize| -> [f32; 3] {
        let o = (y * pw as usize + x) * 4;
        [rgba[o] as f32, rgba[o + 1] as f32, rgba[o + 2] as f32]
    };
    let centring = rects
        .iter()
        .map(|r| {
            let d = |v: f32| (v * scale) as usize;
            let ground = px(
                d(r.origin.x + r.size.width - 3.0),
                d(r.origin.y + r.size.height / 2.0),
            );
            let (x0, y0, x1, y1) = (
                d(r.origin.x),
                d(r.origin.y),
                d(r.origin.x + r.size.width).min(pw as usize),
                d(r.origin.y + r.size.height).min(ph as usize),
            );
            let diff = |x: usize, y: usize| {
                (0..3)
                    .map(|c| (px(x, y)[c] - ground[c]).abs())
                    .fold(0.0, f32::max)
            };
            let max = (y0..y1)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .map(|(x, y)| diff(x, y))
                .fold(0.0, f32::max);
            if max < 8.0 {
                return None;
            }
            let band: Vec<f32> = (y0..y1)
                .map(|y| (x0..x1).map(|x| diff(x, y) / max).fold(0.0, f32::max))
                .collect();
            let first = band.iter().position(|v| *v > 0.1)?;
            let last = band.iter().rposition(|v| *v > 0.1)?;
            let top = (y0 + first) as f32 + 1.0 - band[first].min(1.0);
            let bottom = (y0 + last) as f32 + band[last].min(1.0);
            Some((top + bottom) * 0.5 - (r.origin.y + r.size.height * 0.5) * scale)
        })
        .collect();
    let rt = h
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime");
    let mut p = MockPainter::default();
    rt.tick(
        &[],
        Size {
            width: WIN.width,
            height: WIN.height + 1.0,
        },
        &mut p,
    );
    let (mut sizes, mut families) = (Vec::new(), Vec::new());
    for rec in &p.paragraph_records {
        if let Some(k) = rec.cache_key.as_ref() {
            let (text, family, size, _) = k.paragraph_inputs_for_test();
            if labels.contains(&text) {
                sizes.push(size as f32 / 100.0);
                families.push(family.to_string());
            }
        }
    }
    Rows {
        rects,
        sizes,
        families,
        centring,
        scale,
    }
}

fn open_rows(
    build: Build,
    ty: &str,
    how: Open,
    labels: &[&str],
    cascade: impl Fn(openapp_widgets::Container) -> openapp_widgets::Container + 'static,
) -> Rows {
    let mut h = mount(build, cascade);
    open(&mut h, ty, how);
    rows(&mut h, labels)
}

fn plain(c: openapp_widgets::Container) -> openapp_widgets::Container {
    c
}

/// The cap-band tolerance of w3-06 (`conf_style_label_centring`).
fn tolerance(scale: f32) -> f32 {
    0.5 * scale + 0.15
}

/// Check one host: rows at `want_size`, laid out `round(want × density)`
/// (card `w3-24`; was `stock_h + (want − stock)`), the label ink centred.
/// Returns failure lines.
fn check(leg: &str, stock: &Rows, got: &Rows, want_size: f32) -> Vec<String> {
    let mut out = Vec::new();
    if stock.rects.is_empty()
        || stock.sizes.is_empty()
        || got.rects.is_empty()
        || got.sizes.is_empty()
    {
        out.push(format!(
            "{leg}: premise — rows / labels observed: stock {} / {}, case {} / {}",
            stock.rects.len(),
            stock.sizes.len(),
            got.rects.len(),
            got.sizes.len()
        ));
        return out;
    }
    let want_h = openapp_style::defaults::row_pitch(want_size, &openapp_style::Density::regular());
    for (i, s) in got.sizes.iter().enumerate() {
        if (s - want_size).abs() > 0.01 {
            out.push(format!(
                "{leg}: label {i} painted at {s:.3} px, want {want_size:.3} px"
            ));
        }
    }
    for (i, r) in got.rects.iter().enumerate() {
        if (r.size.height - want_h).abs() > 0.01 {
            out.push(format!(
                "{leg}: row {i} laid out {:.3} px tall for a {want_size:.3} px label (stock {:.3} px at \
                 {:.3} px; want {want_h:.3})",
                r.size.height,
                stock.rects[0].size.height,
                stock.sizes[0]
            ));
        }
    }
    for (i, c) in got.centring.iter().enumerate() {
        match c {
            None => out.push(format!("{leg}: row {i} shows no label ink")),
            Some(off) if off.abs() > tolerance(got.scale) => out.push(format!(
                "{leg}: row {i}'s label ink sits {off:+.2} device px off its row's centre (tolerance {:.2})",
                tolerance(got.scale)
            )),
            Some(_) => {}
        }
    }
    out
}

fn part(size: f32) -> InkSurfaceStyle {
    InkSurfaceStyle::new().font_size(size)
}

// ─── Rule 1: the row part sizes the row ─────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D4 × L4; kind=layout-invariant; mechanism=measure and paint read ONE resolved row style (the row part's type size)
#[test]
fn a_menu_rows_part_type_size_sizes_the_row() {
    on_main(|| {
        let labels = ["HX8", "HX88"];
        let stock = open_rows(
            Rc::new(|| Box::new(menu_button(hx8_def()))),
            "MenuButton",
            Open::Click,
            &labels,
            plain,
        );
        let owner = open_rows(
            Rc::new(|| {
                Box::new(
                    menu_button(hx8_def())
                        .font_size(TRIGGER)
                        .menu_row_style(part(PART)),
                )
            }),
            "MenuButton",
            Open::Click,
            &labels,
            plain,
        );
        let failures = check(
            &format!("MenuButton, trigger {TRIGGER} px, row part {PART} px"),
            &stock,
            &owner,
            PART,
        );
        assert!(
            failures.is_empty(),
            "[w5-82 the owner's case]\n{}",
            failures.join("\n")
        );
    });
}

/// The matrix: every row host with a typed row part (and the pickers' scalar
/// row-size door as the green control), at a part size LARGER than stock.
#[test]
fn every_row_hosts_part_type_size_sizes_its_rows() {
    on_main(|| {
        let labels = ["HX8", "HX88"];
        let picker_labels = ["HX8", "HX88"];
        type Host = (&'static str, &'static str, Open, Build, Build);
        let hosts: Vec<Host> = vec![
            (
                "MenuButton `menu_row_style`",
                "MenuButton",
                Open::Click,
                Rc::new(|| Box::new(menu_button(hx8_def()))),
                Rc::new(|| Box::new(menu_button(hx8_def()).menu_row_style(part(BIG)))),
            ),
            (
                "SplitButton `menu_row_style`",
                "SplitButton",
                Open::Trailing,
                Rc::new(|| Box::new(split_button(Signal::new(false), hx8_def()))),
                Rc::new(|| {
                    Box::new(split_button(Signal::new(false), hx8_def()).menu_row_style(part(BIG)))
                }),
            ),
            (
                "Menu `row_style`",
                "Menu",
                Open::None,
                Rc::new(|| Box::new(menu(hx8_def().items))),
                Rc::new(|| Box::new(menu(hx8_def().items).row_style(part(BIG)))),
            ),
            (
                "Dropdown `row_label_style` (control)",
                "Dropdown",
                Open::Click,
                Rc::new(|| {
                    Box::new(
                        dropdown(Signal::new("c"))
                            .option("c", "Other")
                            .option("a", "HX8")
                            .option("b", "HX88"),
                    )
                }),
                Rc::new(|| {
                    Box::new(
                        dropdown(Signal::new("c"))
                            .option("c", "Other")
                            .option("a", "HX8")
                            .option("b", "HX88")
                            .row_label_style(openapp_widget::LabelStyle::new().font_size(BIG)),
                    )
                }),
            ),
            (
                "Combobox `row_label_style` (control)",
                "Combobox",
                Open::Click,
                Rc::new(|| {
                    Box::new(
                        combobox::<String>(Signal::new(String::new()))
                            .options(Signal::new(vec!["HX8".to_string(), "HX88".to_string()]))
                            .option_label(|s: &String| s.clone()),
                    )
                }),
                Rc::new(|| {
                    Box::new(
                        combobox::<String>(Signal::new(String::new()))
                            .options(Signal::new(vec!["HX8".to_string(), "HX88".to_string()]))
                            .option_label(|s: &String| s.clone())
                            .row_label_style(openapp_widget::LabelStyle::new().font_size(BIG)),
                    )
                }),
            ),
        ];
        let mut failures = Vec::new();
        for (leg, ty, how, stock, styled) in hosts {
            let l: &[&str] = if ty == "Dropdown" || ty == "Combobox" {
                &picker_labels
            } else {
                &labels
            };
            let s = open_rows(stock, ty, how, l, plain);
            let g = open_rows(styled, ty, how, l, plain);
            failures.extend(check(leg, &s, &g, BIG));
        }
        assert!(
            failures.is_empty(),
            "[w5-82 matrix, part {BIG} px]\n{}",
            failures.join("\n")
        );
    });
}

// ─── Rule 2: a menu is its own typographic root; a picker's list follows ───

fn sixteen(c: openapp_widgets::Container) -> openapp_widgets::Container {
    c.font_size(TRIGGER)
}

/// The raster oracle measures the cap band, so the built-in context menu
/// needs the same cap-height labels as the other real menu hosts. Keep the
/// production translation path and all other catalog entries intact.
fn cap_label_text_field() -> Box<dyn Widget> {
    struct CapLabels(openapp_i18n::FluentTranslator);
    impl openapp_i18n::Translator for CapLabels {
        fn translate(
            &self,
            key: &str,
            args: &openapp_i18n::TranslationArgs,
        ) -> std::borrow::Cow<'static, str> {
            match key {
                "context-menu-paste" => std::borrow::Cow::Borrowed("HX8"),
                "context-menu-select-all" => std::borrow::Cow::Borrowed("HX88"),
                _ => openapp_i18n::Translator::translate(&self.0, key, args),
            }
        }
        fn supported_locales(&self) -> &[openapp_geo::Locale] {
            openapp_i18n::Translator::supported_locales(&self.0)
        }
    }
    openapp_i18n::install_translator(std::rc::Rc::new(CapLabels(
        openapp_widgets::bundled_widget_catalog_translator(),
    )));
    Box::new(text_field_bound(Signal::new("hello".to_string())).build())
}

#[test]
fn a_menu_is_its_own_typographic_root_and_a_pickers_list_follows_its_field() {
    on_main(|| {
        // on_main may reuse its thread for another libtest case. Restore the
        // fixture catalog even if an assertion unwinds.
        struct RestoreCatalog;
        impl Drop for RestoreCatalog {
            fn drop(&mut self) {
                openapp_widgets::install_bundled_widget_catalog();
            }
        }
        let _restore_catalog = RestoreCatalog;
        let labels = ["HX8", "HX88"];
        type Kind = (
            &'static str,
            &'static str,
            Open,
            Build,
            &'static [&'static str],
        );
        let menus: Vec<Kind> = vec![
            (
                "MenuButton",
                "MenuButton",
                Open::Click,
                Rc::new(|| Box::new(menu_button(hx8_def()))),
                &["HX8", "HX88"],
            ),
            (
                "SplitButton",
                "SplitButton",
                Open::Trailing,
                Rc::new(|| Box::new(split_button(Signal::new(false), hx8_def()))),
                &["HX8", "HX88"],
            ),
            (
                "a menu in a menu_bar_group",
                "MenuButton",
                Open::Click,
                Rc::new(|| Box::new(menu_bar_group(menu_button(hx8_def())))),
                &["HX8", "HX88"],
            ),
            (
                "the context menu (a TextField's right click)",
                "TextField",
                Open::RightClick,
                Rc::new(cap_label_text_field),
                &["HX8", "HX88"],
            ),
        ];
        let mut failures = Vec::new();
        for (leg, ty, how, build, l) in menus {
            let stock = open_rows(build.clone(), ty, how, l, plain);
            let under = open_rows(build, ty, how, l, sixteen);
            if stock.sizes.is_empty() || under.sizes.is_empty() {
                failures.push(format!("{leg}: premise — no rows observed"));
                continue;
            }
            // Rule 2: the trigger's 16 px does not reach the rows.
            failures.extend(check(
                &format!("{leg} under a {TRIGGER} px trigger"),
                &stock,
                &under,
                stock.sizes[0],
            ));
        }
        // A picker's list follows its field: the same step, scaled with it.
        for (leg, ty, build) in [
            (
                "Dropdown",
                "Dropdown",
                Rc::new(|| {
                    Box::new(
                        dropdown(Signal::new("c"))
                            .option("c", "Other")
                            .option("a", "HX8")
                            .option("b", "HX88"),
                    ) as Box<dyn Widget>
                }) as Build,
            ),
            (
                "Combobox",
                "Combobox",
                Rc::new(|| {
                    Box::new(
                        combobox::<String>(Signal::new(String::new()))
                            .options(Signal::new(vec!["HX8".to_string(), "HX88".to_string()]))
                            .option_label(|s: &String| s.clone()),
                    ) as Box<dyn Widget>
                }) as Build,
            ),
        ] {
            let stock = open_rows(build.clone(), ty, Open::Click, &labels, plain);
            let under = open_rows(build, ty, Open::Click, &labels, sixteen);
            match (stock.sizes.first(), under.sizes.first()) {
                (Some(s), Some(u)) if *u > *s + 0.5 => {}
                (s, u) => failures.push(format!(
                    "{leg}: a picker's list must follow its field under a {TRIGGER} px cascade (stock {s:?}, under {u:?})"
                )),
            }
        }
        // Only the SIZE resets: the family still flows to the menu's rows.
        let fam = open_rows(
            Rc::new(|| Box::new(menu_button(hx8_def()))),
            "MenuButton",
            Open::Click,
            &labels,
            |c| c.font_size(TRIGGER).font_family("Menlo".to_string()),
        );
        if fam.families.is_empty() || fam.families.iter().any(|f| f != "Menlo") {
            failures.push(format!(
                "the reset must be the SIZE only: a trigger's `font_family(\"Menlo\")` must still reach the rows ({:?})",
                fam.families
            ));
        }
        // A scoped theme with a larger type scale DOES reach the menu.
        let stock = open_rows(
            Rc::new(|| Box::new(menu_button(hx8_def()))),
            "MenuButton",
            Open::Click,
            &labels,
            plain,
        );
        let scoped = open_rows(
            Rc::new(|| {
                let theme = with_type_scale_moved(&Theme::light());
                Box::new(with_theme(
                    ThemeSpec::from_roles(theme, false),
                    menu_button(hx8_def()),
                ))
            }),
            "MenuButton",
            Open::Click,
            &labels,
            plain,
        );
        match (stock.sizes.first(), scoped.sizes.first(), stock.rects.first(), scoped.rects.first()) {
            (Some(s), Some(g), Some(sr), Some(gr)) if *g > *s + 0.5 && gr.size.height > sr.size.height + 0.5 => {}
            (s, g, sr, gr) => failures.push(format!(
                "a scoped theme with a larger type scale must grow the menu (stock {s:?} / {:?}, scoped {g:?} / {:?})",
                sr.map(|r| r.size.height),
                gr.map(|r| r.size.height)
            )),
        }
        assert!(
            failures.is_empty(),
            "[w5-82 rule 2]\n{}",
            failures.join("\n")
        );
    });
}

// ─── The reading scale reaches the menu (and its trigger) ──────────────────

/// Resets the process accessibility prefs when dropped (a failing assertion
/// must not leak the scale into a sibling test on the shared worker).
struct PrefsGuard;
impl Drop for PrefsGuard {
    fn drop(&mut self) {
        AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
    }
}

#[test]
fn the_reading_scale_reaches_the_menu_and_its_trigger() {
    on_main(|| {
        let labels = ["HX8", "HX88"];
        let stock = open_rows(
            Rc::new(|| Box::new(menu_button(hx8_def()))),
            "MenuButton",
            Open::Click,
            &labels,
            plain,
        );
        let _guard = PrefsGuard;
        let mut prefs = AccessibilityPreferences::default();
        prefs.text_scale = 1.5;
        AccessibilityPreferences::set_system_for_test(prefs);
        let scaled = open_rows(
            Rc::new(|| Box::new(menu_button(hx8_def()))),
            "MenuButton",
            Open::Click,
            &labels,
            plain,
        );
        let mut failures = Vec::new();
        match stock.sizes.first() {
            Some(s) => failures.extend(check(
                "MenuButton rows at text scale 1.5",
                &stock,
                &scaled,
                s * 1.5,
            )),
            None => failures.push("premise: the stock menu shows its rows".into()),
        }
        // A trigger's own size still does not reach the rows at 1.5.
        let under = open_rows(
            Rc::new(|| Box::new(menu_button(hx8_def()))),
            "MenuButton",
            Open::Click,
            &labels,
            sixteen,
        );
        if let (Some(a), Some(b)) = (scaled.sizes.first(), under.sizes.first()) {
            if (a - b).abs() > 0.01 {
                failures.push(format!(
                    "at text scale 1.5 a {TRIGGER} px trigger moved the rows: {a} → {b}"
                ));
            }
        }
        // The trigger labels: the MenuButton's scales like the Dropdown's
        // (the control) — 1.5 × the stock trigger size.
        for (leg, ty, label, build) in [
            (
                "MenuButton trigger",
                "MenuButton",
                "File",
                Rc::new(|| Box::new(menu_button(menu_def())) as Box<dyn Widget>) as Build,
            ),
            (
                "Dropdown trigger (control)",
                "Dropdown",
                "Apple",
                Rc::new(|| {
                    Box::new(dropdown(Signal::new("a")).option("a", "Apple")) as Box<dyn Widget>
                }) as Build,
            ),
        ] {
            let mut h = mount(build, plain);
            let _ = locate(&h, ty);
            let at = rows(&mut h, &[label]).sizes;
            let want = 14.0 * 1.5;
            if at.is_empty() || at.iter().any(|s| (s - want).abs() > 0.01) {
                failures.push(format!(
                    "{leg}: its label painted at {at:?} px at text scale 1.5, want {want}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-82 reading scale]\n{}",
            failures.join("\n")
        );
    });
}

// ─── Rule 3: a highlighted row's type size is refused, loudly ──────────────

/// The highlighted-row doors take an `InkStateStyle` — a box and ink with NO
/// type size — so a size is refused by the compiler (card `w3-21`), and the
/// runtime refusal is gone. The AP#15 idiom: a source
/// arm, since the refused call does not compile.
#[test]
fn a_highlighted_rows_type_size_is_refused_at_the_door() {
    let src = |rel: &str| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join(rel);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
    };
    let mut findings = Vec::new();
    for (door, file) in [
        ("MenuButton", "menu_button.rs"),
        ("SplitButton", "split_button.rs"),
    ] {
        let text = src(file);
        let sig = "pub fn menu_row_highlighted_style(mut self, style: openapp_widget::InkStateStyle) -> Self";
        if !text.contains(sig) {
            findings.push(format!("{door}::menu_row_highlighted_style does not take an `InkStateStyle` (want `{sig}`)"));
        }
    }
    let chrome = src("menu_chrome.rs");
    if chrome.contains("fn refuse_highlighted_row_size") {
        findings.push(
            "menu_chrome.rs still defines the runtime refusal `refuse_highlighted_row_size`"
                .to_string(),
        );
    }
    assert!(
        findings.is_empty(),
        "[w5-82 rule 3 → w3-21] a highlighted row's type size:\n{}",
        findings.join("\n")
    );
    // Without a size the door is open (ink and fill still style the row).
    on_main(|| {
        let _ = menu_button(menu_def())
            .menu_row_highlighted_style(openapp_widget::InkStateStyle::new());
    });
}

// ─── SheetView: the header bands follow the header type; cells are data ────

#[test]
fn the_sheet_header_bands_follow_the_header_type() {
    on_main(|| {
        fn sheet(header: Option<f32>, row_count: usize) -> Build {
            Rc::new(move || {
                let model = openapp_model::SparseGridModel::new();
                model.set_cell(
                    openapp_model::CellAddr::new(0, 0),
                    openapp_model::CellContent::Value(openapp_model::CellValue::Text("HX8".into())),
                );
                // Isolate typography from longest-address admission using a
                // bounded row domain; the separate large-domain control below
                // verifies that digit admission can enlarge the band.
                let v = sheet_view(model)
                    .row_axis(openapp_grid::engine::AxisMetrics::new(
                        row_count,
                        openapp_widgets_testkit::stock_small_row(),
                    ))
                    .width(320.0)
                    .height(180.0);
                Box::new(match header {
                    Some(s) => v.header_style(part(s)),
                    None => v,
                })
            })
        }
        let measure = |b: Build| {
            let mut h = mount(b, plain);
            let sheet = locate(&h, "SheetView").expect("premise: the sheet is laid out");
            let hits = h.ax_hits();
            let header = hits
                .iter()
                .find(|a| a.node.role == AxRole::ColumnHeader && a.node.state.col_index == Some(0))
                .and_then(|a| a.bounds)
                .expect("premise: column A's header is published");
            let cell = hits
                .iter()
                .find(|a| {
                    a.node.role == AxRole::Cell
                        && a.node.state.row_index == Some(0)
                        && a.node.state.col_index == Some(0)
                })
                .and_then(|a| a.bounds)
                .expect("premise: cell A1 is published");
            let label = rows(&mut h, &["A"]).sizes;
            (
                header.size.height,
                header.origin.x - sheet.origin.x,
                cell.size.height,
                label,
            )
        };
        let (h0, w0, c0, l0) = measure(sheet(None, 100));
        let (h1, w1, c1, l1) = measure(sheet(Some(TRIGGER), 100));
        let (_, wide_domain, _, _) = measure(sheet(None, 1_000_000));
        assert!(
            wide_domain > w0,
            "the full row address domain must admit its longer native labels"
        );
        let mut failures = Vec::new();
        let stock_type = l0.first().copied().unwrap_or(f32::NAN);
        if l1.first().is_none_or(|s| (s - TRIGGER).abs() > 0.01) {
            failures.push(format!(
                "the header label paints at {l1:?}, the part says {TRIGGER}"
            ));
        }
        if (h1 - (h0 + (TRIGGER - stock_type))).abs() > 0.01 {
            failures.push(format!(
                "the column-header band is {h1:.3} px tall at a {TRIGGER} px header (stock {h0:.3} at {stock_type:.3}) — it must follow the header type"
            ));
        }
        if (w1 - w0 * TRIGGER / stock_type).abs() > 0.01 {
            failures.push(format!(
                "the row-header band is {w1:.3} px wide at a {TRIGGER} px header (stock {w0:.3}) — it must scale with the header type"
            ));
        }
        if (c1 - c0).abs() > 0.01 {
            failures.push(format!("a cell row moved from {c0} to {c1} px — a grid track is model data, not header type"));
        }
        assert!(
            failures.is_empty(),
            "[w5-82 SheetView header bands]\n{}",
            failures.join("\n")
        );
    });
}
