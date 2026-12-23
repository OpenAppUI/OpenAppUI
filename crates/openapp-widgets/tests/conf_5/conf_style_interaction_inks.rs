//! ===========================================================================
//! **Style-consistency sniffer — INTERACTION INKS (selection, inherited-ink
//! borders, the disabled factor, literal radii).**
//! ===========================================================================
//!
//! Pins findings U1 / U2 / U3 / U5 of
//! `docs/build/style-axes/reports/investigation-2026-09-19.md`:
//!
//! 1. **Selection highlight** — a widget's selection ink is OBSERVED, never
//!    listed: it is built / driven twice (item selected or highlighted, and
//!    not), both full frames are recorded into a `MockPainter`, and the ink is
//!    the colours of the fills present only in the "with" frame (hairlines ≤ 2px
//!    — carets, underlines — are not a highlight). That ink must move with at
//!    least one colour role, and must NOT move with an ancestor's `.color(..)`.
//! 2. **Borders / rules** — mounted under a parent `.color(<sentinel>)`, no
//!    stroke and no hairline fill may change colour (`defaults.rs`: a border is
//!    "a ROLE, never the inherited text ink"). Wider fills that follow the ink
//!    are washes: report-only. **A glyph is not a rule** (card `w5-74`): a
//!    path a widget strokes as a GLYPH (a submenu chevron, a check mark, a
//!    stepper arrow) is INK — it follows the inherited text colour like a
//!    label. The oracle tells the two apart by the paint op's ROLE: a glyph is
//!    painted through `Painter::stroke_glyph`, which the recording painter
//!    names in its glyph channel — never by "any stroked path", so a glyph
//!    painted as a plain `stroke_path` in the inherited ink is still a rule
//!    that follows the ink.
//! 3. **Disabled** — every stock `disabled` slot carries ONE opacity factor; no
//!    widget hard-codes its own; and the behavioural factor table.
//! 4. **Radius** — source arm complementing the behavioural
//!    `radius_ramp_reaches_every_rounded_rect`: no literal / private-const
//!    radius argument in widget paint code.
//!
//! Frames come from the real input pipeline (`WidgetApp` → `HeadlessHarness`:
//! clicks, keys, popups) and are then recorded by ticking the app's MAIN
//! `Runtime` into a `MockPainter` under a changed viewport (which repaints the
//! whole window, so damage tracking cannot hide an op).
//!
//! RED by design; no allow-list. `NOT_SWEPT` is a completeness roster.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::rda_source;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use openapp_geo::{Point, Rect, Size};
use openapp_grid::engine::Selection2D;
use openapp_model::CellAddr;
use openapp_model::{MapTreeModel, SparseGridModel, VecModel};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Stroke};
use openapp_platform::event::{Key, Modifiers};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{defaults, ButtonVariantKind, GroundRole, StyleSlots, Theme};
use openapp_widget::{PaintCtx, Renderable, Sizable, StyleProps, Styled, Widget, WidgetApp};
use openapp_widgets::{
    calendar_view, chip, column_view, command_palette, container, list_view, rich_doc_area,
    segmented_control, selectable_row, sheet_view, tab_panel, table_view, text, time_picker,
    CalendarDate, Time, Tree,
};

use crate::common::on_main;
use crate::style_support::overlay::{center, locate, open_click, overlay_cases, WIN};
use crate::style_support::roster::{
    brand_a, framed, roster, sweep_table, sweep_tree, with_mode_flipped, with_role_moved, Case,
    Oracle, FRAME, INSET, ROLE_NAMES,
};
use crate::style_support::scan::{all_source_files, production_lines, widgets_src};

/// The ancestor text ink of the inherited-ink lanes — no role, pack or palette value.
const SENTINEL_INK: Color = Color::rgb(0xE6, 0x19, 0xC8);
const PARK: Point = openapp_geo::space::Point::new(620.0, 505.0);
/// A frame of one small widget is a few hundred calls. `SheetView` without a
/// definite size paints its whole address space (17 000 000 calls, 6 s a tick).
const MAX_CALLS_PER_FRAME: usize = 200_000;

// ─────────────────────────────────────────────────────────────────────────────
// ONE FULL FRAME, as ops.
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    FillRect,
    FillRrect,
    Circle,
    StrokeRect,
    StrokeRrect,
    StrokePath,
    /// A `stroke_glyph` (card `w5-74`): a glyph, INK — never a rule.
    GlyphStroke,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Op {
    kind: Kind,
    /// Centi-px `(x, y, w, h)`; zeros for a path.
    rect: (i64, i64, i64, i64),
    rgba: u32,
    /// Product of the enclosing `push_layer` opacities, in 1/1000.
    layer: u32,
}

impl Op {
    fn is_stroke(&self) -> bool {
        matches!(
            self.kind,
            Kind::StrokeRect | Kind::StrokeRrect | Kind::StrokePath
        )
    }
    /// Smaller side in centi-px.
    fn short_side(&self) -> i64 {
        self.rect.2.min(self.rect.3)
    }
    fn area(&self) -> i64 {
        self.rect.2 * self.rect.3
    }
}

#[derive(Default)]
struct Shot {
    ops: Vec<Op>,
    /// Keyed label text → (ink rgba, enclosing layer product in 1/1000).
    labels: BTreeMap<String, (u32, u32)>,
}

/// A paint op's rect, as the integer key `Op::rect` carries.
type Bounds = (i64, i64, i64, i64);
/// A text label's `(rgba, layer)`.
type LabelInk = (u32, u32);

fn centi(v: f32) -> i64 {
    (v * 100.0).round() as i64
}

fn rect_key<S>(r: &openapp_geo::space::Rect<S>) -> (i64, i64, i64, i64) {
    (
        centi(r.origin.x),
        centi(r.origin.y),
        centi(r.size.width),
        centi(r.size.height),
    )
}

fn rgba(c: Color) -> u32 {
    ((c.r() as u32) << 24) | ((c.g() as u32) << 16) | ((c.b() as u32) << 8) | (c.a() as u32)
}

fn hex(v: u32) -> String {
    format!("#{v:08X}")
}

fn shot_of(m: &MockPainter) -> Shot {
    let mut shot = Shot::default();
    let mut layers: Vec<f32> = Vec::new();
    let mut paragraph = 0usize;
    for (i, call) in m.calls.iter().enumerate() {
        let layer = (layers.iter().product::<f32>() * 1000.0).round() as u32;
        let mut push = |kind, rect, paint: &Paint| {
            if let Paint::Solid(c) = paint {
                shot.ops.push(Op {
                    kind,
                    rect,
                    rgba: rgba(*c),
                    layer,
                });
            }
        };
        match call {
            PaintCall::PushLayer { opacity } => layers.push(*opacity),
            PaintCall::PopLayer => {
                layers.pop();
            }
            PaintCall::FillRect { rect, paint } => push(Kind::FillRect, rect_key(rect), paint),
            PaintCall::FillRrect { rect, paint, .. } => {
                push(Kind::FillRrect, rect_key(rect), paint)
            }
            PaintCall::StrokeRrect { rect, paint, .. } => {
                push(Kind::StrokeRrect, rect_key(rect), paint)
            }
            PaintCall::StrokePath { paint, .. } => {
                let glyph = m.glyph_strokes.iter().any(|g| g.call_index == i);
                push(
                    if glyph {
                        Kind::GlyphStroke
                    } else {
                        Kind::StrokePath
                    },
                    (0, 0, 0, 0),
                    paint,
                )
            }
            PaintCall::Other => {
                if let Some(s) = m.stroke_rects.iter().find(|s| s.call_index == i) {
                    push(Kind::StrokeRect, rect_key(&s.rect), &s.paint);
                }
                if let Some(c) = m.circles.iter().find(|c| c.call_index == i) {
                    let d = centi(c.radius * 2.0);
                    let r = (
                        centi(c.center.x - c.radius),
                        centi(c.center.y - c.radius),
                        d,
                        d,
                    );
                    push(Kind::Circle, r, &c.paint);
                }
            }
            PaintCall::DrawParagraph { .. } => {
                if let Some(key) = m
                    .paragraph_records
                    .get(paragraph)
                    .and_then(|r| r.cache_key.as_ref())
                {
                    let (text, _, _, ink) = key.paragraph_inputs_for_test();
                    shot.labels.insert(text.to_string(), (ink, layer));
                }
                paragraph += 1;
            }
            _ => {}
        }
    }
    shot
}

struct Stage {
    h: HeadlessHarness<WidgetApp>,
    theme: Signal<Theme>,
    base: Theme,
}

fn stage_with(
    theme: &Theme,
    ink: Option<Color>,
    build: fn() -> Box<dyn Widget>,
    customize: fn(WidgetApp) -> WidgetApp,
) -> Stage {
    let sig = Signal::new(theme.clone());
    let app = WidgetApp::new(move || {
        let body = container().body(framed(build()));
        WidgetApp::root(match ink {
            Some(c) => body.color(c),
            None => body,
        })
    })
    .theme(sig.clone());
    let mut h = HeadlessHarness::new(customize(app), WIN);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    Stage {
        h,
        theme: sig,
        base: theme.clone(),
    }
}

fn stage(theme: &Theme, ink: Option<Color>, build: fn() -> Box<dyn Widget>) -> Stage {
    stage_with(theme, ink, build, |app| app)
}

impl Stage {
    /// [`Self::capture`] after re-theming the SAME mounted (and driven) app.
    fn capture_under(&mut self, theme: &Theme) -> Shot {
        self.base = theme.clone();
        self.capture()
    }

    /// One FULL frame of the current state. The first tick settles whatever
    /// the last input or theme write left pending; the second paints into the
    /// recorder under a viewport one pixel taller, and a viewport change
    /// repaints the whole window — damage tracking cannot hide an op.
    fn capture(&mut self) -> Shot {
        if self.theme.peek() != self.base {
            self.theme.set(self.base.clone());
        }
        let rt = self
            .h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime");
        rt.tick(&[], WIN, &mut MockPainter::default());
        let taller = Size {
            width: WIN.width,
            height: WIN.height + 1.0,
        };
        let mut p = MockPainter::default();
        rt.tick(&[], taller, &mut p);
        assert!(
            p.calls.len() <= MAX_CALLS_PER_FRAME,
            "one {}×{} frame recorded {} paint calls (> {MAX_CALLS_PER_FRAME}): an UNBOUNDED paint — \
             the fixture under the pointer-free centre is {:?}; give it a definite size",
            WIN.width,
            WIN.height,
            p.calls.len(),
            self.h.hit_chain(Point::new (  INSET + FRAME.width / 2.0,  INSET + FRAME.height / 2.0 ))
                .iter().map(|e| e.type_name).collect::<Vec<_>>()
        );
        shot_of(&p)
    }

    /// [`Self::capture`] minus the text CARET, which is text ink by design and
    /// never a rule. A caret is recognised by what only a caret does: after a
    /// typed character the hairline is gone from its place and an identical one
    /// (same size, colour, layer) stands elsewhere. A popup that merely closes
    /// on the keystroke leaves no such twin, so its rules stay audited.
    fn capture_without_caret(&mut self) -> Shot {
        let mut shot = self.capture();
        self.h.type_str("x");
        {
            let __w606_frame_count: u64 = 2;
            let _ = self.h.now();
            for _ in 0..__w606_frame_count {
                let _ = self.h.tick();
            }
        };
        let after = self.capture().ops;
        let twin = |o: &Op| {
            after.iter().any(|t| {
                (t.kind, t.rect.2, t.rect.3, t.rgba, t.layer)
                    == (o.kind, o.rect.2, o.rect.3, o.rgba, o.layer)
            })
        };
        shot.ops.retain(|o| {
            !(o.short_side() > 0 && o.short_side() <= 200 && !after.contains(o) && twin(o))
        });
        shot
    }

    /// The widget's bounds, or the whole frame when it is not hit-testable.
    fn bounds(&self, type_name: &str) -> Rect {
        locate(&self.h, type_name).unwrap_or(openapp_geo::space::Rect::new(
            INSET,
            INSET,
            FRAME.width,
            FRAME.height,
        ))
    }

    fn topmost_popup(&self) -> Option<Rect> {
        let ids = self.h.mounted_popup_ids();
        ids.into_iter()
            .rev()
            .find_map(|id| self.h.widget_bounds(id))
    }
}

fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
}

// ─────────────────────────────────────────────────────────────────────────────
// SYNTHETIC WIDGETS — the discriminator controls' offenders and clean cases.
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
enum Synth {
    /// Selection fill = a constant (offender of 1a).
    SelConst(bool),
    /// Selection fill = `theme.primary` (clean for 1a and 1b).
    SelPrimary(bool),
    /// Selection fill = the inherited ink at an alpha (offender of 1b).
    SelInk(bool),
    /// Border stroked + hairline filled + wash filled from the inherited ink.
    InkChrome,
    /// Border stroked with `defaults::border`, hairline with `defaults::rule`.
    RoleChrome,
    /// A chevron stroked in the inherited ink — as a GLYPH (`stroke_glyph`,
    /// ink: clean) or as a plain path (`stroke_path`: a rule following the
    /// ink, an offender). Card `w5-74`.
    InkChevron {
        glyph: bool,
    },
    /// Disabled by ONE 0.5 layer / by colour alpha 0x4D / by both.
    DimLayer(bool),
    DimAlpha(bool),
    DimDouble(bool),
}

struct SynthWidget(Synth);

impl Renderable for SynthWidget {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let theme = ctx.app_theme_handle();
        let ink = ctx.theme.ink(ctx.app_theme());
        let fill = |ctx: &mut PaintCtx<'_>, c: Color| ctx.painter.fill_rect(b, &Paint::Solid(c));
        let rule = openapp_geo::space::Rect::new(
            b.origin.x,
            b.origin.y + b.size.height - 1.0,
            b.size.width,
            1.0,
        );
        match self.0 {
            Synth::SelConst(on) | Synth::SelPrimary(on) | Synth::SelInk(on) => {
                fill(ctx, theme.surface);
                if on {
                    let c = match self.0 {
                        Synth::SelConst(_) => Color::rgba(0x8E, 0x8E, 0x93, 0x26),
                        Synth::SelPrimary(_) => theme.primary,
                        _ => ink.with_alpha(40),
                    };
                    fill(ctx, c);
                }
            }
            Synth::InkChrome => {
                fill(ctx, ink.with_alpha(0x22));
                ctx.painter
                    .fill_rect(rule, &Paint::Solid(ink.with_alpha(64)));
                ctx.painter.stroke_rrect(
                    b,
                    4.0,
                    &Paint::Solid(ink.with_alpha(64)),
                    &Stroke::default(),
                );
            }
            Synth::InkChevron { glyph } => {
                let chevron = openapp_paint::PathBuilder::new()
                    .move_to(
                        openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
                            b.origin.x + 4.0,
                            b.origin.y + 4.0,
                        ),
                    )
                    .line_to(
                        openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
                            b.origin.x + 8.0,
                            b.origin.y + 8.0,
                        ),
                    )
                    .line_to(
                        openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
                            b.origin.x + 4.0,
                            b.origin.y + 12.0,
                        ),
                    )
                    .build();
                if glyph {
                    ctx.painter
                        .stroke_glyph(&chevron, &Paint::Solid(ink), &Stroke::default());
                } else {
                    ctx.painter
                        .stroke_path(&chevron, &Paint::Solid(ink), &Stroke::default());
                }
            }
            Synth::RoleChrome => {
                fill(ctx, theme.surface);
                ctx.painter
                    .fill_rect(rule, &Paint::Solid(defaults::rule(&theme)));
                ctx.painter.stroke_rrect(
                    b,
                    4.0,
                    &Paint::Solid(defaults::border(&theme)),
                    &Stroke::default(),
                );
            }
            Synth::DimLayer(off) | Synth::DimAlpha(off) | Synth::DimDouble(off) => {
                let layer = off && !matches!(self.0, Synth::DimAlpha(_));
                let alpha = off && !matches!(self.0, Synth::DimLayer(_));
                if layer {
                    ctx.painter.push_layer(0.5);
                }
                fill(
                    ctx,
                    if alpha {
                        theme.primary.with_alpha(0x4D)
                    } else {
                        theme.primary
                    },
                );
                if layer {
                    ctx.painter.pop_layer();
                }
            }
        }
    }
}

impl Widget for SynthWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 120.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
}

macro_rules! synth {
    ($s:expr) => {
        || -> Box<dyn Widget> { Box::new(SynthWidget($s)) }
    };
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. SELECTION INK (U1)
// ─────────────────────────────────────────────────────────────────────────────

struct SelCase {
    name: &'static str,
    type_name: &'static str,
    /// `src/`-relative files whose selection paint this case exercises.
    files: &'static [&'static str],
    with: fn() -> Box<dyn Widget>,
    without: fn() -> Box<dyn Widget>,
    /// Real input after the mount, for the "with" and the "without" frame.
    drive_with: fn(&mut Stage, Rect),
    drive_without: fn(&mut Stage, Rect),
}

fn idle(_: &mut Stage, _: Rect) {}

fn park(s: &mut Stage, _: Rect) {
    {
        let _ =
            s.h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(PARK).build());
        {
            let __w606_frame_count: u64 = 2;
            let _ = s.h.now();
            for _ in 0..__w606_frame_count {
                let _ = s.h.tick();
            }
        };
    }
}

fn select_all(s: &mut Stage, r: Rect) {
    {
        let __w606_input_0 = &mut *s;
        let __w606_input_1 = r;
        let s: &mut Stage = __w606_input_0;
        let r: Rect = __w606_input_1;

        let _ = s.h.click_at(center(r));
        {
            let __w606_frame_count: u64 = 3;
            let _ = s.h.now();
            for _ in 0..__w606_frame_count {
                let _ = s.h.tick();
            }
        };
    };
    let _ = s.h.chord(primary(), Key::Character("a".to_string()));
    {
        let __w606_frame_count: u64 = 3;
        let _ = s.h.now();
        for _ in 0..__w606_frame_count {
            let _ = s.h.tick();
        }
    };
}

fn type_hello(s: &mut Stage, r: Rect) {
    {
        let __w606_input_0 = &mut *s;
        let __w606_input_1 = r;
        let s: &mut Stage = __w606_input_0;
        let r: Rect = __w606_input_1;

        let _ = s.h.click_at(center(r));
        {
            let __w606_frame_count: u64 = 3;
            let _ = s.h.now();
            for _ in 0..__w606_frame_count {
                let _ = s.h.tick();
            }
        };
    };
    s.h.type_str("hello world");
    {
        let __w606_frame_count: u64 = 3;
        let _ = s.h.now();
        for _ in 0..__w606_frame_count {
            let _ = s.h.tick();
        }
    };
}

fn type_hello_select_all(s: &mut Stage, r: Rect) {
    type_hello(s, r);
    let _ = s.h.chord(primary(), Key::Character("a".to_string()));
    {
        let __w606_frame_count: u64 = 3;
        let _ = s.h.now();
        for _ in 0..__w606_frame_count {
            let _ = s.h.tick();
        }
    };
}

fn hover_first_row(s: &mut Stage, r: Rect) {
    {
        let _ = s.h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove::new(openapp_geo::space::Point::new(
                r.origin.x + r.size.width / 2.0,
                r.origin.y + 12.0,
            ))
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = s.h.now();
            for _ in 0..__w606_frame_count {
                let _ = s.h.tick();
            }
        };
    }
}

fn open(s: &mut Stage, r: Rect) {
    open_click(&mut s.h, r);
}

fn open_hover_popup_row(s: &mut Stage, r: Rect) {
    open(s, r);
    if let Some(p) = s.topmost_popup() {
        {
            let _ = s.h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove::new(openapp_geo::space::Point::new(
                    p.origin.x + p.size.width / 2.0,
                    p.origin.y + 16.0,
                ))
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = s.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = s.h.tick();
                }
            };
        }
    }
}

/// The open list at rest with its cursor EMPTY: the pointer visits a row and
/// parks (a pointer-set cursor leaves with the pointer, ruling F2). Card
/// `w6-05b1` (F9): an open Dropdown lights its committed row as its cursor's
/// seed, so plain `open` is no longer the unlit frame.
fn open_rested(s: &mut Stage, r: Rect) {
    open_hover_popup_row(s, r);
    park(s, r);
}

fn open_arrow_down(s: &mut Stage, r: Rect) {
    open(s, r);
    let _ = s.h.press_key(Key::ArrowDown);
    {
        let __w606_frame_count: u64 = 3;
        let _ = s.h.now();
        for _ in 0..__w606_frame_count {
            let _ = s.h.tick();
        }
    };
}

/// Open the breadcrumb's "…" popup through real input (the roster case's own
/// opener); no row is highlighted yet.
fn open_ellipsis(s: &mut Stage, _: Rect) {
    use crate::style_support::new_fixture_support::{prepare, Contract, Open};
    let contract = Contract::PopupBody {
        trigger: "Breadcrumb",
        observed: "EllipsisSegmentList",
        open: Open::Ellipsis,
    };
    prepare(&mut s.h, contract, "EllipsisSegmentList").expect("the ellipsis popup opens");
}

/// The same popup with its first row highlighted from the keyboard.
fn open_ellipsis_arrow_down(s: &mut Stage, r: Rect) {
    open_ellipsis(s, r);
    let _ = s.h.press_key(Key::ArrowDown);
    {
        let __w606_frame_count: u64 = 3;
        let _ = s.h.now();
        for _ in 0..__w606_frame_count {
            let _ = s.h.tick();
        }
    };
}

fn roster_build(name: &str) -> fn() -> Box<dyn Widget> {
    roster()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("roster case {name}"))
        .build
}

fn miller() -> MapTreeModel<u64, String> {
    let mut t = MapTreeModel::<u64, String>::new(0, "root".into());
    t.insert_child(0, 10, "Apples".into()).unwrap();
    t.insert_child(0, 11, "Bananas".into()).unwrap();
    t.insert_child(10, 100, "Granny Smith".into()).unwrap();
    t
}

fn sheet(cell: Option<(usize, usize)>) -> Box<dyn Widget> {
    let mut sel = Selection2D::default();
    if let Some((row, col)) = cell {
        sel.click(CellAddr::new(row as u32, col as u32));
    }
    // DEFINITE size: an unsized SheetView paints its whole address space.
    Box::new(
        sheet_view(SparseGridModel::new())
            .selection(Signal::new(sel))
            .width(320.0)
            .height(200.0),
    )
}

/// A single focusable text field with some text (the caret-filter sample).
fn focusable_field() -> Box<dyn Widget> {
    Box::new(
        openapp_widgets::text_field(openapp_text::EditHistory::new(
            openapp_text::GapBuffer::from("sample".to_string()),
        ))
        .build(),
    )
}

fn palette() -> Box<dyn Widget> {
    Box::new(
        command_palette::<String>(Signal::new(true)).items(Signal::new(vec![
            "alpha".to_string(),
            "beta".to_string(),
            "gamma".to_string(),
        ])),
    )
}

fn list(selected: Option<usize>) -> Box<dyn Widget> {
    // Card `w5-24`: the list selects by the item's key (the item).
    let rows = vec!["one".to_string(), "two".to_string(), "three".to_string()];
    let mut sel = openapp_model::Selection::new(openapp_model::SelectionMode::Single);
    if let Some(i) = selected {
        sel.click(rows[i].clone());
    }
    Box::new(
        list_view(VecModel::from(rows), |s: &String, _| text(s.clone()))
            .selection(Signal::new(sel), |s: &String| s.clone()),
    )
}

macro_rules! sel {
    ($name:literal, $ty:literal, $files:expr, $with:expr, $without:expr) => {
        sel!($name, $ty, $files, $with, $without, idle, idle)
    };
    ($name:literal, $ty:literal, $files:expr, $with:expr, $without:expr, $dw:expr, $dwo:expr) => {
        SelCase {
            name: $name,
            type_name: $ty,
            files: $files,
            with: $with,
            without: $without,
            drive_with: $dw,
            drive_without: $dwo,
        }
    };
}

// A real split original row is required to reach the windowed cell painter.
// Whole-row continuous cells exercise a different branch in content.rs.
fn paged_cell_selection_fixture() -> Box<dyn Widget> {
    use openapp_text::{
        CellParagraph, DocCaret, PageSetup, RichDocModel, RichStyle, SharedRichDocModel,
        StyledParagraphCell, StyledString,
    };
    let mut model = RichDocModel::new();
    model.insert_table_block(DocCaret::start(), 1, 1);
    assert!(model.set_page_setup(
        PageSetup::default()
            .with_page_width(340.0)
            .with_page_height(220.0)
            .with_margin_left(12.0)
            .with_margin_right(12.0)
            .with_margin_top(12.0)
            .with_margin_bottom(12.0)
    ));
    assert!(model.set_table_row_can_split(1, 0, true));
    assert!(model.set_table_cell(
        1,
        openapp_model::CellAddr { row: 0, col: 0 },
        StyledParagraphCell::default().with_paras(vec![CellParagraph::default()
            .with_text(StyledString::with_text(
                "alpha beta gamma delta ".repeat(32),
                RichStyle::plain()
            ))
            .unwrap()])
    ));
    Box::new(
        openapp_widgets::rich_doc_area_shared(SharedRichDocModel::new(model))
            .font_size(16.0)
            .paged(true),
    )
}
fn drive_paged_cell_selection(stage: &mut Stage, selected: bool) {
    let (handle, slot) = {
        let runtime = stage
            .h
            .app()
            .runtime(WindowId::MAIN)
            .expect("selection fixture runtime");
        let id = runtime
            .find(openapp_platform::query::Query::type_name("RichDocArea").mounted())
            .first()
            .copied()
            .expect("actual mounted document");
        let arena = runtime.arena();
        let area = (arena.get(id).expect("document owner") as &dyn std::any::Any)
            .downcast_ref::<openapp_widgets::RichDocArea>()
            .expect("native document owner");
        (
            area.handle(),
            area.table_cell_rect_for_test(1, 0, 0)
                .expect("actual first physical cell band"),
        )
    };
    let pieces = handle
        .with_page_layout(|layout| {
            layout
                .pages()
                .iter()
                .flat_map(|page| page.slices.iter())
                .filter_map(|slice| slice.table_pieces.as_ref())
                .flatten()
                .filter(|piece| piece.row == 0)
                .count()
        })
        .expect("prepared native page layout");
    assert!(
        pieces > 1,
        "non-vacuity: the original row must split into actual native cell windows"
    );
    if selected {
        stage
            .h
            .click_at(Point::new(slot.origin.x + 12.0, slot.origin.y + 12.0));
        stage.h.tick_until_idle();
        assert!(
            handle.active_cell().is_some(),
            "pointer enters the actual split-cell story"
        );
        stage.h.chord(primary(), Key::Character("a".into()));
        stage.h.tick_until_idle();
        assert_eq!(
            handle.selected_text().map(|t| t.to_string()).as_deref(),
            Some("alpha beta gamma delta ".repeat(32).as_str()),
            "the selection covers the actual original cell source, including later physical pieces"
        );
    } else {
        assert!(
            handle.active_cell().is_none(),
            "the baseline has no selected cell"
        );
    }
    // Select-all can reveal its endpoint on a later page. Compare the same
    // physical destination in both frames so moving paper is not counted as ink.
    handle.scroll_to_page(0);
    stage.h.tick_until_idle();
}

fn selection_cases() -> Vec<SelCase> {
    let editor = |name: &'static str, files: &'static [&'static str]| {
        let build = roster_build(name);
        SelCase {
            name,
            type_name: name,
            files,
            with: build,
            without: build,
            drive_with: select_all,
            drive_without: |s, r| {
                let _ = s.h.click_at(center(r));
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = s.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = s.h.tick();
                    }
                };
            },
        }
    };
    vec![
        // The canvas editors: the selected clip / node against the same
        // document with nothing selected.
        sel!(
            "TimelineView (selected clip)",
            "TimelineView",
            &["timeline_view/mod.rs"],
            || {
                let view = crate::style_support::canvas_editor_fixtures::timeline();
                let _ = view.handle().select(openapp_widgets::TimelineObject::Clip(
                    openapp_widgets::TimelineClipId::new(10),
                ));
                Box::new(view.width(600.).height(360.))
            },
            || Box::new(
                crate::style_support::canvas_editor_fixtures::timeline()
                    .width(600.)
                    .height(360.)
            ),
            idle,
            idle
        ),
        sel!(
            "NodeGraph (selected node)",
            "NodeGraph",
            &["node_graph/mod.rs"],
            || {
                let view = crate::style_support::canvas_editor_fixtures::graph();
                let _ = view.handle().select(openapp_widgets::GraphObject::Node(
                    openapp_widgets::GraphNodeId::new(1),
                ));
                Box::new(view.width(600.).height(360.))
            },
            || Box::new(
                crate::style_support::canvas_editor_fixtures::graph()
                    .width(600.)
                    .height(360.)
            ),
            idle,
            idle
        ),
        sel!(
            "MenuBar (focused title)",
            "MenuBar",
            &["menu_bar.rs"],
            || Box::new(openapp_widgets::MenuBar::new(
                openapp_platform_services::MenuDef::new(
                    "Application",
                    vec![openapp_platform_services::MenuItem::submenu(
                        openapp_platform_services::MenuDef::new("File", vec![])
                    )]
                )
            )),
            || Box::new(openapp_widgets::MenuBar::new(
                openapp_platform_services::MenuDef::new(
                    "Application",
                    vec![openapp_platform_services::MenuItem::submenu(
                        openapp_platform_services::MenuDef::new("File", vec![])
                    )]
                )
            )),
            |s, _| {
                s.h.press_key(Key::Tab);
                s.h.tick_until_idle();
            },
            idle
        ),
        sel!(
            "ListView",
            "ListView",
            &["list_view.rs"],
            || list(Some(1)),
            || list(None)
        ),
        sel!(
            "TableView",
            "TableView",
            &["table_view.rs"],
            || Box::new(table_view(sweep_table()).selection(
                Signal::new(openapp_model::Selection::single(1)),
                |table_row| table_row.index()
            )),
            || Box::new(table_view(sweep_table()).selection(
                Signal::new(openapp_model::Selection::default()),
                |table_row| table_row.index()
            ))
        ),
        sel!(
            "Tree",
            "Tree",
            &["tree/widget.rs"],
            || Box::new(
                Tree::new(sweep_tree(), openapp_widgets::TreeCell::display)
                    .selection(Signal::new(openapp_model::Selection::default()))
            ),
            || Box::new(
                Tree::new(sweep_tree(), openapp_widgets::TreeCell::display)
                    .selection(Signal::new(openapp_model::Selection::default()))
            ),
            |s, r| {
                let _ = s.h.click_at(openapp_geo::space::Point::new(
                    r.origin.x + 60.0,
                    r.origin.y + 10.0,
                ));
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = s.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = s.h.tick();
                    }
                };
                {
                    let _ = s.h.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove::new(PARK).build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = s.h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = s.h.tick();
                        }
                    };
                }
            },
            idle
        ),
        sel!(
            "ColumnView",
            "ColumnView",
            &["column_view.rs"],
            || Box::new(
                column_view(miller(), openapp_widgets::TreeCell::display)
                    .selection(Signal::new(openapp_model::Selection::single(10u64)))
            ),
            || Box::new(
                column_view(miller(), openapp_widgets::TreeCell::display)
                    .selection(Signal::new(openapp_model::Selection::default()))
            )
        ),
        sel!(
            "SheetView",
            "SheetView",
            &["sheet_view.rs", "sheet_view/sheet_overflow.rs"],
            || sheet(Some((2, 1))),
            || sheet(None)
        ),
        sel!(
            "CalendarView",
            "CalendarView",
            &["calendar_view.rs"],
            || Box::new(calendar_view(Signal::new(CalendarDate::from_ymd(
                2026, 1, 15
            )))),
            || Box::new(calendar_view(Signal::new(CalendarDate::from_ymd(
                2026, 1, 22
            ))))
        ),
        // Card w5-122: the field the keyboard types into, marked while the
        // picker has the focus (a click focuses it; without it, no mark).
        sel!(
            "TimePicker (active field)",
            "TimePicker",
            &["time_picker.rs"],
            || Box::new(time_picker(Signal::new(Time::from_hms(14, 5, 0)))),
            || Box::new(time_picker(Signal::new(Time::from_hms(14, 5, 0)))),
            |s, r| {
                let _ = s.h.click_at(center(r));
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = s.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = s.h.tick();
                    }
                };
            },
            idle
        ),
        sel!(
            "TabPanel (active tab)",
            "TabPanel",
            &["tab_panel.rs"],
            || Box::new(
                tab_panel(Signal::new(0u8))
                    .tab(0u8, "One", text("body"))
                    .tab(1u8, "Two", text("body"))
            ),
            || Box::new(
                tab_panel(Signal::new(1u8))
                    .tab(0u8, "One", text("body"))
                    .tab(1u8, "Two", text("body"))
            )
        ),
        sel!(
            "SegmentedControl (selected segment)",
            "SegmentedControl",
            &["segmented_control/mod.rs"],
            || Box::new(
                segmented_control(Signal::new(0u8))
                    .segment(0u8, "A")
                    .segment(1u8, "B")
            ),
            || Box::new(
                segmented_control(Signal::new(1u8))
                    .segment(0u8, "A")
                    .segment(1u8, "B")
            )
        ),
        sel!(
            "Menu (highlighted row)",
            "Menu",
            &["menu_chrome.rs", "menu_widget.rs"],
            roster_build("Menu"),
            roster_build("Menu"),
            hover_first_row,
            park
        ),
        sel!(
            "Dropdown (popup row)",
            "Dropdown",
            &["dropdown.rs"],
            // Card `w6-05b1` (F9): the unlit frame rests with the cursor empty.
            roster_build("Dropdown"),
            roster_build("Dropdown"),
            open_hover_popup_row,
            open_rested
        ),
        sel!(
            "Breadcrumb (ellipsis popup row)",
            "Breadcrumb",
            &["breadcrumb.rs"],
            roster_build("EllipsisSegmentList"),
            roster_build("EllipsisSegmentList"),
            open_ellipsis_arrow_down,
            open_ellipsis
        ),
        sel!(
            "Combobox (popup row)",
            "Combobox",
            &["combobox.rs"],
            roster_build("Combobox"),
            roster_build("Combobox"),
            open_arrow_down,
            open
        ),
        sel!(
            "CommandPalette (popup row)",
            "CommandPalette",
            &["command_palette.rs"],
            palette,
            palette,
            |s, _| {
                let _ = s.h.press_key(Key::ArrowDown);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = s.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = s.h.tick();
                    }
                };
            },
            idle
        ),
        sel!(
            "SelectableRow",
            "SelectableRow",
            &["selectable_row.rs"],
            || Box::new(selectable_row(text("row")).selected(Signal::new(true))),
            || Box::new(selectable_row(text("row")).selected(Signal::new(false)))
        ),
        sel!(
            "Chip (selection)",
            "Chip",
            &["chip/chip_widget.rs"],
            || Box::new(chip("Tag").value(Signal::new(true))),
            || Box::new(chip("Tag").value(Signal::new(false)))
        ),
        editor(
            "TextField",
            &[
                "text_field.rs",
                "selection_paint.rs",
                "editor/mod.rs",
                "editor/paint.rs",
            ],
        ),
        editor(
            "TextArea",
            &["text_area.rs", "editor/mod.rs", "editor/paint.rs"],
        ),
        editor(
            "RichTextField",
            &["rich_text_field.rs", "editor/mod.rs", "editor/paint.rs"],
        ),
        editor(
            "RichTextArea",
            &["rich_text_area.rs", "editor/mod.rs", "editor/paint.rs"],
        ),
        editor("CodeArea", &["code_area.rs", "editor/mod.rs"]),
        sel!(
            "RichDocArea",
            "RichDocArea",
            &[
                "rich_doc_area/paint.rs",
                "rich_doc_area/content.rs",
                "editor/mod.rs"
            ],
            || Box::new(rich_doc_area()),
            || Box::new(rich_doc_area()),
            type_hello_select_all,
            type_hello
        ),
        sel!(
            "RichDocArea (split cell)",
            "RichDocArea",
            &["rich_doc_area/content/cell_piece_paint.rs"],
            paged_cell_selection_fixture,
            paged_cell_selection_fixture,
            |s, _| drive_paged_cell_selection(s, true),
            |s, _| drive_paged_cell_selection(s, false)
        ),
        sel!(
            "Text (selectable)",
            "Text",
            &["text.rs"],
            || Box::new(text("select these words").selectable(true)),
            || Box::new(text("select these words").selectable(true)),
            |s: &mut Stage, r: Rect| {
                let _ = s.h.double_click_at(openapp_geo::space::Point::new(
                    r.origin.x + 12.0,
                    r.origin.y + r.size.height / 2.0,
                ));
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = s.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = s.h.tick();
                    }
                };
            },
            idle
        ),
    ]
}

/// Source files with a selection-dependent paint branch that no [`SelCase`]
/// exercises, each with the reason. A ROSTER (structure), not a list of findings.
const NOT_SWEPT: &[(&str, &str)] = &[
    ("rich_doc_area/addressed_find.rs", "Find match geometry and its query-highlight brush, not an item-selection fill; native addressed Find and note continuation checks exercise its original-source rectangles"),
    ("sheet_view/sheet_move.rs", "selection-border preview exists only during an admitted native drag, not the static selected/unselected fixture; sheet_drag_move checks preview and cancel/stale-source pixel restoration"),
    ("chart/interact.rs", "a chart's selected MARK is outlined in the ink, never filled with the selection pair: a data mark's colour is its series' identity (the palette slot), so a selection wash would recolour the datum it marks"),
    ("radio.rs", "`selected` is the CHECKED option's dot — a control's value mark like Checkbox's tick, audited at rest by the token matrix sweep; not an item-selection highlight"),
    ("preedit_underline.rs", "IME preedit underline (its `selection` is the IME's target clause) — text decoration drawn in the text ink by design"),
    // Card `w3-28c` — a candidate once the detector reads a file's whole
    // `fn paint…` family: `paint_misspelled_squiggles` queries
    // `selection_rects` for the word's band and `paint_bristles_for_word_rect`
    // fills it.
    ("squiggle.rs", "spell-check squiggle — `selection_rects` is the misspelled word's GEOMETRY query (paragraph-local band), and the bristles are a text decoration in the squiggle ink; no selection state is painted"),
    // styleable-adoption family 1 — these five became candidates when the
    // persistent ON state stopped being four private spellings and became the
    // shared `selected` slot, so the word now appears in their paint bodies.
    // They are on the same side of this roster's line as `radio.rs` above: a
    // CONTROL's own state mark, not an item-selection highlight inside a
    // collection. The look of each is audited at rest by the pseudo-state
    // token matrix and, for the slot itself, by
    // `conf_style_one_selected_mechanism`.
    ("button.rs", "`selected` is a ToggleButton's LATCH — the control's own ON state (a push Button rejects the target outright), not a selection among items"),
    ("menu_button.rs", "`selected` is the OPEN trigger — the control's own state while its menu is down; the HIGHLIGHTED menu row, which IS an item selection, is swept as the `Menu (highlighted row)` case"),
];

/// A highlight is an area; hairlines (caret, underline) are ≤ 2px on one side.
fn is_area_fill(o: &Op) -> bool {
    !o.is_stroke() && o.short_side() > 200 && (o.rgba & 0xff) != 0
}

fn selection_ink_from(with: &Shot, without: &Shot) -> BTreeSet<u32> {
    let base: BTreeSet<&Op> = without.ops.iter().collect();
    with.ops
        .iter()
        .filter(|o| is_area_fill(o) && !base.contains(o))
        .map(|o| o.rgba)
        .collect()
}

/// The case's selection ink under each of `themes`: the two apps are mounted
/// and driven ONCE, then re-themed in place (one capture per theme).
fn selection_inks(themes: &[Theme], ink: Option<Color>, case: &SelCase) -> Vec<BTreeSet<u32>> {
    let mut stages = [
        (case.with, case.drive_with),
        (case.without, case.drive_without),
    ]
    .map(|(build, drive)| {
        let mut s = stage(&themes[0], ink, build);
        let r = s.bounds(case.type_name);
        drive(&mut s, r);
        s
    });
    themes
        .iter()
        .map(|t| {
            let with = stages[0].capture_under(t);
            selection_ink_from(&with, &stages[1].capture_under(t))
        })
        .collect()
}

fn selection_ink(theme: &Theme, ink: Option<Color>, case: &SelCase) -> BTreeSet<u32> {
    selection_inks(std::slice::from_ref(theme), ink, case).remove(0)
}

fn hex_set(set: &BTreeSet<u32>) -> String {
    set.iter().map(|c| hex(*c)).collect::<Vec<_>>().join(", ")
}

/// 1a verdict lines for one case: every selection colour no single-role move moves.
fn role_blind_selection_inks(case: &SelCase) -> Vec<String> {
    let base_theme = brand_a();
    let mut themes = vec![base_theme.clone(), with_mode_flipped(&base_theme)];
    themes.extend((0..ROLE_NAMES.len()).map(|i| with_role_moved(&base_theme, i)));
    let mut inks = selection_inks(&themes, None, case);
    let (base, mode, moved) = (inks.remove(0), inks.remove(0), inks);
    if base.is_empty() {
        return vec![format!(
            "{}: NO selection fill was observed — the selected and the unselected frame paint the \
             same area fills: either the widget gives selection no highlight at all, or the \
             fixture failed to select; neither is a green",
            case.name
        )];
    }
    base.iter()
        .filter(|c| moved.iter().all(|m| m.contains(c)))
        .map(|c| {
            format!(
                "{}: selection ink {} is identical under all {} single-role moves ({}) — expected \
                 a colour derived from a theme role, so a brand recolours every selection alike",
                case.name,
                hex(*c),
                ROLE_NAMES.len(),
                if mode.contains(c) {
                    "a true constant"
                } else {
                    "a mode-switched constant: it moves with `is_dark` only"
                }
            )
        })
        .collect()
}

/// 1b verdict lines for one case: selection colours that moved with the ancestor ink.
fn ink_riding_selection_inks(case: &SelCase) -> Vec<String> {
    let theme = brand_a();
    let plain = selection_ink(&theme, None, case);
    let inked = selection_ink(&theme, Some(SENTINEL_INK), case);
    let gone: BTreeSet<u32> = plain.difference(&inked).copied().collect();
    if gone.is_empty() {
        return Vec::new();
    }
    let came: BTreeSet<u32> = inked.difference(&plain).copied().collect();
    vec![format!(
        "{}: selection ink [{}] became [{}] under a parent `.color({})` — expected the SAME ink: \
         a selection highlight is a role, not a tint of whatever text colour an ancestor set",
        case.name,
        hex_set(&gone),
        hex_set(&came),
        hex(rgba(SENTINEL_INK))
    )]
}

#[test]
fn every_selection_ink_tracks_a_color_role() {
    let offenders: Vec<String> = on_main(|| {
        setup();
        selection_cases()
            .iter()
            .flat_map(role_blind_selection_inks)
            .collect()
    });
    assert!(
        offenders.is_empty(),
        "{} selection highlight(s) read no colour role (finding U1 — one theme-driven selection \
         source, e.g. `defaults::selection_fill(theme)`):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn selection_ink_does_not_ride_the_inherited_text_ink() {
    let offenders: Vec<String> = on_main(|| {
        setup();
        selection_cases()
            .iter()
            .flat_map(ink_riding_selection_inks)
            .collect()
    });
    assert!(
        offenders.is_empty(),
        "{} selection highlight(s) are derived from the INHERITED text ink (finding U1 / U2):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn report_selection_inks() {
    let rows: Vec<(&'static str, BTreeSet<u32>)> = on_main(|| {
        setup();
        selection_cases()
            .iter()
            .map(|c| (c.name, selection_ink(&brand_a(), None, c)))
            .collect()
    });
    let oracle = Oracle::for_theme(&brand_a(), &[]);
    eprintln!("\n── selection ink per widget (brand_a, light) ──");
    for (name, ink) in rows {
        let cells: Vec<String> = ink
            .iter()
            .map(|c| {
                let color = Color::rgba((c >> 24) as u8, (c >> 16) as u8, (c >> 8) as u8, *c as u8);
                format!("{} [{:?}]", hex(*c), oracle.classify(color))
            })
            .collect();
        eprintln!(
            "{name:<38}{}",
            if cells.is_empty() {
                "(none observed)".into()
            } else {
                cells.join(", ")
            }
        );
    }
}

/// Bodies of `fn paint…` in one file's production lines, as `(first line, text)`.
fn paint_fn_bodies(lines: &[(usize, String)]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let code = &lines[i].1;
        let is_paint_fn = code.find("fn paint").is_some_and(|at| {
            code[at + 8..]
                .chars()
                .next()
                .is_some_and(|c| c == '(' || c == '_' || c == '<')
        });
        // Button/menu frame resolution is part of their paint recipe; it
        // intentionally lives outside a `paint_*` function after B04/B05.
        let is_frame_resolver = ["resolve_button_frame", "default_chrome", "styled_chrome"]
            .iter()
            .any(|name| code.contains(&format!("fn {name}(")));
        if !is_paint_fn && !is_frame_resolver {
            i += 1;
            continue;
        }
        let (start, mut depth, mut opened, mut body) = (lines[i].0, 0i32, false, String::new());
        while i < lines.len() {
            let l = &lines[i].1;
            depth += l.matches('{').count() as i32 - l.matches('}').count() as i32;
            opened |= l.contains('{');
            body.push_str(l);
            body.push('\n');
            i += 1;
            if (opened && depth <= 0) || (!opened && l.contains(';')) {
                break;
            }
        }
        out.push((start, body));
    }
    out
}

const SELECTION_WORDS: &[&str] = &["selected", "selection", "highlight"];
const FILL_CALLS: &[&str] = &[
    "fill_rect(",
    "fill_rrect(",
    "fill_circle(",
    "paint_box",
    "fill_rule(",
    // card `w3-13` — the shared resolved-surface sequence. Routing a widget's
    // fill through it removes `fill_rrect` from its paint body, and without
    // this needle the widget would drop out of this roster unnoticed.
    "paint_resolved_surface(",
    "paint_styled_surface(",
];

// The control paints are a `paint_*` family by the paint-body convention
// (`paint_style` reads the `selected` state, `paint_fill` / `paint_mark` fill),
// so a file is read across ALL its `fn paint…` bodies: the family IS the file's
// paint path.
fn has_selection_paint_branch(lines: &[(usize, String)]) -> bool {
    use syn::visit::Visit;
    struct LiveSelection(bool);
    impl<'ast> Visit<'ast> for LiveSelection {
        fn visit_ident(&mut self, id: &'ast syn::Ident) {
            let name = id.to_string().to_lowercase();
            self.0 |= SELECTION_WORDS.iter().any(|word| name.contains(word));
        }
        fn visit_field_value(&mut self, field: &'ast syn::FieldValue) {
            if matches!(&field.member,syn::Member::Named(id) if id=="selected")
                && matches!(&field.expr,syn::Expr::Lit(syn::ExprLit {lit:syn::Lit::Bool(value),..}) if !value.value)
            {
                return;
            }
            syn::visit::visit_field_value(self, field);
        }
        fn visit_macro(&mut self, mac: &'ast syn::Macro) {
            let raw = mac.tokens.to_string();
            let lexed = xtask::walk::lex(&raw).expect("paint macro tokens must lex");
            let lower = lexed.code().to_lowercase();
            self.0 |= SELECTION_WORDS.iter().any(|word| lower.contains(word));
        }
    }
    let bodies = paint_fn_bodies(lines);
    let family = bodies
        .iter()
        .map(|(_, body)| body.as_str())
        .collect::<String>();
    let mut live = LiveSelection(false);
    for (_, body) in bodies {
        if let Ok(function) = syn::parse_str::<syn::ItemFn>(&body) {
            live.visit_block(&function.block);
        } else {
            let declaration = syn::parse_str::<syn::TraitItemFn>(&body).unwrap_or_else(|error| {
                panic!("paint family declaration must parse: {error}: {body}")
            });
            if let Some(block) = &declaration.default {
                live.visit_block(block);
            }
        }
    }
    live.0 && FILL_CALLS.iter().any(|f| family.contains(f))
}

#[test]
fn every_selection_painting_source_file_has_a_case() {
    let candidates: BTreeSet<String> = all_source_files()
        .into_iter()
        .filter(|f| {
            has_selection_paint_branch(&production_lines(
                &std::fs::read_to_string(widgets_src().join(f)).unwrap(),
            ))
        })
        .collect();
    let cases = selection_cases();
    let covered: BTreeSet<&str> = cases.iter().flat_map(|c| c.files.iter().copied()).collect();
    let excused: BTreeSet<&str> = NOT_SWEPT.iter().map(|(f, _)| *f).collect();
    let missing: Vec<&String> = candidates
        .iter()
        .filter(|f| !covered.contains(f.as_str()) && !excused.contains(f.as_str()))
        .collect();
    let stale: Vec<&&str> = excused
        .iter()
        .filter(|f| !candidates.contains(**f))
        .collect();
    let phantom: Vec<&&str> = covered
        .iter()
        .filter(|f| !widgets_src().join(f).exists())
        .collect();
    assert!(
        missing.is_empty() && stale.is_empty() && phantom.is_empty(),
        "the selection-ink cases drifted from the source. A file is a candidate when a `fn paint…` \
         body mentions {SELECTION_WORDS:?} and fills.\n\
         candidates with NO `SelCase` and no `NOT_SWEPT` reason: {missing:?}\n\
         `NOT_SWEPT` rows that are no longer candidates: {stale:?}\n\
         `SelCase::files` naming a file that does not exist: {phantom:?}"
    );
}

#[test]
fn control_selection_ink_detector() {
    on_main(|| {
        setup();
        let case = |with, without| SelCase {
            name: "Synth",
            type_name: "SynthWidget",
            files: &[],
            with,
            without,
            drive_with: idle,
            drive_without: idle,
        };
        let constant = case(
            synth!(Synth::SelConst(true)),
            synth!(Synth::SelConst(false)),
        );
        let role = case(
            synth!(Synth::SelPrimary(true)),
            synth!(Synth::SelPrimary(false)),
        );
        let inked = case(synth!(Synth::SelInk(true)), synth!(Synth::SelInk(false)));
        let blind = case(
            synth!(Synth::SelPrimary(true)),
            synth!(Synth::SelPrimary(true)),
        );

        assert_eq!(
            selection_ink(&brand_a(), None, &constant),
            BTreeSet::from([0x8E8E_9326])
        );
        let a = role_blind_selection_inks(&constant);
        assert!(
            a.len() == 1 && a[0].contains("#8E8E9326") && a[0].contains("true constant"),
            "{a:?}"
        );
        assert!(ink_riding_selection_inks(&constant).is_empty());

        assert_eq!(
            selection_ink(&brand_a(), None, &role),
            BTreeSet::from([rgba(brand_a().primary)])
        );
        assert!(
            role_blind_selection_inks(&role).is_empty(),
            "a `primary` selection is clean"
        );
        assert!(ink_riding_selection_inks(&role).is_empty());

        assert!(
            role_blind_selection_inks(&inked).is_empty(),
            "the ink is `on_background` at rest"
        );
        let b = ink_riding_selection_inks(&inked);
        assert!(b.len() == 1 && b[0].contains("#E619C828"), "{b:?}");

        let none = role_blind_selection_inks(&blind);
        assert!(
            none.len() == 1 && none[0].contains("NO selection fill"),
            "{none:?}"
        );
    });
}

#[test]
fn control_selection_source_candidate_reader() {
    let src = "impl W {\n    // fn paint(&self) { if selected { p.fill_rect(r, &x); } }\n    \
               fn paint_rows(&self, p: &mut P) {\n        if self.is_selected(i) {\n            \
               p.fill_rect(r, &x);\n        }\n    }\n    fn handle(&self) { let selected = 1; }\n}\n";
    assert!(has_selection_paint_branch(&production_lines(src)));
    for resolver in ["resolve_button_frame", "default_chrome", "styled_chrome"] {
        let source = format!("fn {resolver}() {{ let selected = true; }}\nfn paint() {{ paint_resolved_surface(ctx, bounds); }}");
        assert!(
            has_selection_paint_branch(&production_lines(&source)),
            "frame resolver {resolver} remains audited"
        );
        let source = format!("// fn {resolver}() {{ let selected = true; }}\nfn paint() {{ paint_resolved_surface(ctx, bounds); }}");
        assert!(
            !has_selection_paint_branch(&production_lines(&source)),
            "a commented resolver is not live selection"
        );
    }
    let no_fill =
        "fn paint(&self) {\n    let selected = true;\n}\nfn other() { p.fill_rect(r, &x); }\n";
    assert!(!has_selection_paint_branch(&production_lines(no_fill)));
    let tests_only = "fn paint(&self) {}\n#[cfg(test)]\nmod tests {\n    fn paint_x() { if selected { p.fill_rect(r, &x); } }\n}\n";
    assert!(!has_selection_paint_branch(&production_lines(tests_only)));
    let declaration = "fn paint_selected(&self);\nfn paint_fill(&self) { p.fill_rect(r,&x); }";
    assert!(
        !has_selection_paint_branch(&production_lines(declaration)),
        "a bodyless declaration reads no selection"
    );
    let invisible = Op {
        kind: Kind::FillRect,
        rect: (0, 0, 1000, 1000),
        rgba: 0x12345600,
        layer: 1000,
    };
    assert!(
        !is_area_fill(&invisible),
        "transparent operations carry no ink"
    );
    assert!(
        is_area_fill(&Op {
            rgba: 0x123456ff,
            ..invisible
        }),
        "opaque area fills remain audited"
    );
    let false_field =
        "fn paint(&self) { paint_item(State { selected: false }, || p.fill_rect(r,&x)); }";
    assert!(
        !has_selection_paint_branch(&production_lines(false_field)),
        "a path with no ON segment is not selection paint"
    );
    for live in ["fn paint(&self) { paint_item(State { selected: true }, || p.fill_rect(r,&x)); }",
        "fn paint(&self) { paint_item(State { selected: self.on.get() }, || p.fill_rect(r,&x)); }",
        "fn paint(&self) { paint_item(State { selected: false }, || p.fill_rect(r,&x)); if self.selected {p.fill_rect(r,&x);} }"] {
        assert!(has_selection_paint_branch(&production_lines(live)),"live selection still requires a case: {live}");
    }
    // Card `w3-28c` — the paint-body convention: the state read and the fill
    // live in sibling `paint_*` fns of one family; the file is a candidate.
    let family = "impl W {\n    fn paint_style(&self) -> S {\n        let selected = self.on.get();\n        S { selected }\n    }\n    \
                  fn paint_fill(&self, p: &mut P) {\n        p.fill_rrect(r, 2.0, &x);\n    }\n}\n";
    assert!(has_selection_paint_branch(&production_lines(family)));
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. BORDERS / RULES vs THE INHERITED INK (U2)
// ─────────────────────────────────────────────────────────────────────────────

fn keyed(shot: &Shot) -> BTreeMap<(Kind, Bounds, usize), u32> {
    let mut seen: BTreeMap<(Kind, Bounds), usize> = BTreeMap::new();
    shot.ops
        .iter()
        .map(|o| {
            let n = seen.entry((o.kind, o.rect)).or_insert(0);
            *n += 1;
            ((o.kind, o.rect, *n), o.rgba)
        })
        .collect()
}

/// `(borders / rules, washes)` whose colour changed between the two frames.
fn ink_followers(name: &str, plain: &Shot, inked: &Shot) -> (Vec<String>, Vec<String>) {
    // (is a line, kind, before, after) → (count, first rect)
    let mut groups: BTreeMap<(bool, Kind, u32, u32), (usize, Bounds)> = BTreeMap::new();
    let other = keyed(inked);
    for ((kind, rect, n), before) in keyed(plain) {
        // A glyph is ink: it SHOULD follow the inherited text colour.
        if kind == Kind::GlyphStroke {
            continue;
        }
        let Some(after) = other
            .get(&(kind, rect, n))
            .copied()
            .filter(|a| *a != before)
        else {
            continue;
        };
        let op = Op {
            kind,
            rect,
            rgba: before,
            layer: 1000,
        };
        let is_line = op.is_stroke() || (op.short_side() > 0 && op.short_side() <= 150);
        groups
            .entry((is_line, kind, before, after))
            .or_insert((0, rect))
            .0 += 1;
    }
    let (mut lines, mut washes) = (Vec::new(), Vec::new());
    for ((is_line, kind, before, after), (count, rect)) in groups {
        let px = |v: i64| v as f32 / 100.0;
        let what = format!(
            "{name}: {count}× {kind:?} (first: {}×{} at {}, {}) is {} plainly and {} under a parent \
             `.color({})` — it follows the inherited text ink",
            px(rect.2), px(rect.3), px(rect.0), px(rect.1), hex(before), hex(after), hex(rgba(SENTINEL_INK))
        );
        if is_line {
            lines.push(what)
        } else {
            washes.push(what)
        }
    }
    (lines, washes)
}

/// Every roster case at rest, plus every overlay the pixel lane can open.
fn ink_follower_sweep() -> (Vec<String>, Vec<String>) {
    on_main(|| {
        setup();
        let theme = brand_a();
        let (mut lines, mut washes) = (Vec::new(), Vec::new());
        let mut absorb = |(l, w): (Vec<String>, Vec<String>)| {
            lines.extend(l);
            washes.extend(w);
        };
        for case in roster() {
            let [plain, inked] = [None, Some(SENTINEL_INK)]
                .map(|ink| stage(&theme, ink, case.build).capture_without_caret());
            absorb(ink_followers(case.name, &plain, &inked));
        }
        for case in overlay_cases() {
            let [plain, inked] = [None, Some(SENTINEL_INK)].map(|ink| {
                let mut s = stage_with(&theme, ink, case.build, case.customize);
                let r = s.bounds(case.type_name);
                (case.open)(&mut s.h, r);
                s.capture_without_caret()
            });
            absorb(ink_followers(
                &format!("{} [open overlay]", case.name),
                &plain,
                &inked,
            ));
        }
        let cases = selection_cases();
        for case in cases
            .iter()
            .filter(|c| ["ColumnView", "SheetView", "CommandPalette (popup row)"].contains(&c.name))
        {
            let [plain, inked] = [None, Some(SENTINEL_INK)]
                .map(|ink| stage(&theme, ink, case.with).capture_without_caret());
            absorb(ink_followers(case.name, &plain, &inked));
        }
        lines.sort();
        lines.dedup();
        washes.sort();
        washes.dedup();
        (lines, washes)
    })
}

#[test]
fn no_border_or_rule_follows_the_inherited_ink() {
    let (lines, _) = ink_follower_sweep();
    assert!(
        lines.is_empty(),
        "{} border / rule / separator op(s) take their colour from the INHERITED text ink \
         (finding U2; `openapp_style::defaults`: a rule is `on_background` @ 0x40 and a border @ \
         0x73 — \"a ROLE, never the inherited text ink\"; a parent's `.color(..)` must recolour \
         text and glyphs only). Strokes, and fills ≤ 1.5px on one side:\n  {}",
        lines.len(),
        lines.join("\n  ")
    );
}

#[test]
fn report_washes_that_follow_the_inherited_ink() {
    let (_, washes) = ink_follower_sweep();
    eprintln!(
        "\n── area fills that follow a parent `.color(..)` (washes — not a contract yet): {} ──",
        washes.len()
    );
    for w in washes {
        eprintln!("  {w}");
    }
}

#[test]
fn control_inherited_ink_detector() {
    on_main(|| {
        setup();
        let theme = brand_a();
        let run = |build: fn() -> Box<dyn Widget>| {
            let [plain, inked] = [None, Some(SENTINEL_INK)]
                .map(|ink| stage(&theme, ink, build).capture_without_caret());
            ink_followers("Synth", &plain, &inked)
        };
        let (lines, washes) = run(synth!(Synth::InkChrome));
        assert_eq!(
            lines.len(),
            2,
            "the ink stroke AND the ink hairline are flagged: {lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("StrokeRrect"))
                && lines
                    .iter()
                    .any(|l| l.contains("FillRect") && l.contains("×1 at")),
            "{lines:?}"
        );
        assert!(lines.iter().all(|l| l.contains("#E619C840")), "{lines:?}");
        assert_eq!(
            washes.len(),
            1,
            "the ink wash is reported, not asserted: {washes:?}"
        );
        let (lines, washes) = run(synth!(Synth::RoleChrome));
        assert!(
            lines.is_empty() && washes.is_empty(),
            "role-derived chrome is clean: {lines:?} {washes:?}"
        );
        // w5-74 — a glyph in the inherited ink is ink (clean); the SAME path
        // stroked as a plain path is a rule following the ink (flagged).
        let (lines, washes) = run(synth!(Synth::InkChevron { glyph: true }));
        assert!(
            lines.is_empty() && washes.is_empty(),
            "a glyph in the ink is ink: {lines:?} {washes:?}"
        );
        let (lines, _) = run(synth!(Synth::InkChevron { glyph: false }));
        assert!(
            lines.len() == 1 && lines[0].contains("StrokePath"),
            "a plain path in the inherited ink is a rule that follows it: {lines:?}"
        );
        // Harness control: the recording painter names a `stroke_glyph` in its
        // glyph channel (a painter that forgot to would make the glyph verdict
        // vacuous), and records the stroke itself as the path it draws.
        let mut m = MockPainter::new();
        let path = openapp_paint::PathBuilder::<openapp_geo::space::Committed>::new()
            .move_to(openapp_geo::space::Point::new(0.0, 0.0))
            .line_to(openapp_geo::space::Point::new(4.0, 4.0))
            .build();
        openapp_paint::Painter::stroke_path(
            &mut m,
            &path,
            &Paint::Solid(SENTINEL_INK),
            &Stroke::default(),
        );
        openapp_paint::Painter::stroke_glyph(
            &mut m,
            &path,
            &Paint::Solid(SENTINEL_INK),
            &Stroke::default(),
        );
        assert!(
            m.glyph_strokes.len() == 1
                && m.glyph_strokes[0].call_index == 1
                && matches!(m.calls[1], PaintCall::StrokePath { .. }),
            "the mock names exactly the glyph stroke: {:?}",
            m.glyph_strokes
        );
        // The caret filter removes the caret — and only the caret (the
        // synthetic hairline above went through the same filter).
        // The caret filter removes the caret — and only the caret. The sample
        // is a plain focused TextField (w3-33). The CommandPalette this used
        // to sample drew a LOOKALIKE caret in the body's inherited ink from a
        // 0×0 proxy field; its search row is now a real TextField, and a
        // TextField's caret is its OWN text ink (the field's role, not a
        // parent `.color(..)`), so the filter is proven on the caret itself:
        // exactly the one hairline the filter drops is the caret.
        let mut s = stage(&theme, None, focusable_field);
        let _ = s.h.press_key(openapp_platform::Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = s.h.now();
            for _ in 0..__w606_frame_count {
                let _ = s.h.tick();
            }
        };
        let with = s.capture().ops;
        let mut s = stage(&theme, None, focusable_field);
        let _ = s.h.press_key(openapp_platform::Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = s.h.now();
            for _ in 0..__w606_frame_count {
                let _ = s.h.tick();
            }
        };
        let without = s.capture_without_caret().ops;
        let dropped: Vec<_> = with.iter().filter(|o| !without.contains(o)).collect();
        assert!(
            dropped.len() == 1
                && matches!(dropped[0].kind, Kind::FillRect)
                && dropped[0].short_side() > 0
                && dropped[0].short_side() <= 200,
            "the caret filter drops exactly the focused field's caret hairline: {dropped:?}"
        );
        assert_eq!(
            without.len() + 1,
            with.len(),
            "the caret filter drops nothing but the caret"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. DISABLED (U3)
// ─────────────────────────────────────────────────────────────────────────────

pub(crate) const BUTTON_VARIANTS: [ButtonVariantKind; 5] = [
    ButtonVariantKind::Primary,
    ButtonVariantKind::Secondary,
    ButtonVariantKind::Destructive,
    ButtonVariantKind::Toolbar,
    ButtonVariantKind::Link,
];

/// One stock pack instance: its label, the GROUND it is painted on (`None`
/// when the pack declares no pointer rungs, so it has no ground to be wrong
/// about), and the slots.
///
/// The ground is data, not a guess parsed out of the label: a pointer layer
/// takes the ink of the surface it lands on, and only the caller of the pack
/// knows which of the pack's fills is live (card `w3-13`).
pub(crate) type Pack = fn(&Theme) -> Vec<(String, Option<GroundRole>, StyleSlots)>;

/// Every public `-> StyleSlots` pack of `openapp_style::defaults`, by name —
/// kept honest against the source by `control_slot_pack_table_is_complete`.
pub(crate) const SLOT_PACKS: &[(&str, Pack)] = &[
    ("slider_slots", |t| {
        vec![(
            String::new(),
            Some(GroundRole::Primary),
            defaults::slider_slots(t),
        )]
    }),
    ("range_slider_slots", |t| {
        vec![(
            String::new(),
            Some(GroundRole::Primary),
            defaults::range_slider_slots(t),
        )]
    }),
    ("dial_slots", |t| {
        vec![(
            String::new(),
            Some(GroundRole::Primary),
            defaults::dial_slots(t),
        )]
    }),
    ("button_slots", |t| {
        BUTTON_VARIANTS
            .iter()
            .map(|v| {
                // The variant's ground, from the style crate's own exhaustive
                // map (`ButtonVariantKind` is `#[non_exhaustive]`): `primary` /
                // `error` / `secondary`, and the page for a toolbar button,
                // whose base is transparent.
                (
                    format!("{v:?}"),
                    Some(defaults::button_ground(*v)),
                    defaults::button_slots(t, *v),
                )
            })
            .collect()
    }),
    // No pointer rungs at all — the text family never responds to hover or
    // press — so no ground.
    ("text_field_slots", |t| {
        vec![(String::new(), None, defaults::text_field_slots(t))]
    }),
    // Heat 1 / U5-7 — the same text family with a filled well (the FindBar's
    // search / replace fields): no pointer rungs either.
    ("filled_text_field_slots", |t| {
        vec![(String::new(), None, defaults::filled_text_field_slots(t))]
    }),
    // A popup trigger's base fill is `surface`; its hover / press washes land
    // on it (family 3).
    ("trigger_slots", |t| {
        vec![(
            String::new(),
            Some(GroundRole::Surface),
            defaults::trigger_slots(t),
        )]
    }),
    // The number-field stepper capsule sits on the neutral `secondary` fill.
    ("stepper_slots", |t| {
        vec![(
            String::new(),
            Some(GroundRole::Secondary),
            defaults::stepper_slots(t),
        )]
    }),
    // badge-chip-styled — the Chip's stock pack, one per variant kind.
    ("chip_slots", |t| {
        [
            defaults::ChipVariantKind::Filled,
            defaults::ChipVariantKind::Outlined,
            defaults::ChipVariantKind::Soft,
        ]
        .iter()
        .flat_map(|v| {
            // BOTH grounds a chip can wear: its variant's own fill, and the
            // `primary` selection identity it puts on when selected. Sweeping
            // only the first would hide exactly the case where a pack washes a
            // primary fill with the neutral ink (card `w3-13`).
            [
                (format!("{v:?}"), defaults::chip_ground(*v)),
                (format!("{v:?}/selected"), GroundRole::Primary),
            ]
            .map(|(name, ground)| (name, Some(ground), defaults::chip_slots(t, *v, ground)))
        })
        .collect()
    }),
    // styleable-adoption family 1 — the two packs this card added: a radio
    // group had no storage at all, and the segmented control kept its stock
    // look in a widget-private `styled_fallback` where no roster could read it.
    // A radio option's cell sits on the page.
    ("radio_slots", |t| {
        vec![(
            String::new(),
            Some(GroundRole::Background),
            defaults::radio_slots(t),
        )]
    }),
    // Both of a segmented control's surfaces - the neutral TRACK and the pill
    // raised out of it - take the neutral ink.
    ("segmented_control_slots", |t| {
        vec![(
            String::new(),
            Some(GroundRole::Secondary),
            defaults::segmented_control_slots(t),
        )]
    }),
    // styleable-adoption family 4 — the node-backed widgets. A disclosure
    // header and a selectable row sit on the page (a row's hover lands on its
    // quiet selection, whose ground is the page too); a sidebar pane declares
    // no pointer rungs, so it has no ground to be wrong about.
    ("disclosure_group_slots", |t| {
        vec![(
            String::new(),
            Some(GroundRole::Background),
            defaults::disclosure_group_slots(t),
        )]
    }),
    ("selectable_row_slots", |t| {
        vec![(
            String::new(),
            Some(GroundRole::Background),
            defaults::selectable_row_slots(t),
        )]
    }),
    ("sidebar_slots", |t| {
        vec![(String::new(), None, defaults::sidebar_slots(t))]
    }),
    // A sheet cell carries no pointer state (w5-70): only its `selected` look.
    ("sheet_cell_slots", |t| {
        vec![(String::new(), None, defaults::sheet_cell_slots(t))]
    }),
    // A row host's washes land on its row: on the page for an unselected row,
    // on the selection ground for a selected one — in both focus states.
    ("collection_slots", |t| {
        [false, true]
            .into_iter()
            .flat_map(|focused| {
                [GroundRole::Background, defaults::selection_ground(focused)].map(|ground| {
                    (
                        format!("focused={focused}/{ground:?}"),
                        Some(ground),
                        defaults::collection_slots(t, focused, ground),
                    )
                })
            })
            .collect()
    }),
    // A breadcrumb's washes land on its chips, whose ground is the page they
    // quietly lift off.
    ("breadcrumb_slots", |t| {
        vec![(
            String::new(),
            Some(GroundRole::Background),
            defaults::breadcrumb_slots(t),
        )]
    }),
    // The tab bar is the neutral track; the active tab is raised out of it and
    // takes the page ink, the washes land on the track (the SegmentedControl
    // pair).
    ("tab_panel_slots", |t| {
        vec![(
            String::new(),
            Some(GroundRole::Secondary),
            defaults::tab_panel_slots(t),
        )]
    }),
];

fn defaults_source() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-style/src/defaults.rs");
    rda_source::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// Names of `pub fn … -> StyleSlots` in production code.
fn public_slot_packs(source: &str) -> BTreeSet<String> {
    let lines = production_lines(source);
    let mut out = BTreeSet::new();
    for (i, (_, code)) in lines.iter().enumerate() {
        let Some(at) = code.find("pub fn ") else {
            continue;
        };
        let name: String = code[at + 7..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let mut signature = String::new();
        for (_, l) in &lines[i..] {
            signature.push_str(l);
            if l.contains('{') || l.contains(';') {
                break;
            }
        }
        if signature
            .split('{')
            .next()
            .unwrap_or("")
            .contains("-> StyleSlots")
        {
            out.insert(name);
        }
    }
    out
}

fn enum_variants(source: &str, name: &str) -> Vec<String> {
    let lines = production_lines(source);
    let head = format!("pub enum {name}");
    lines
        .iter()
        .skip_while(|(_, l)| !l.contains(&head))
        .skip(1)
        .take_while(|(_, l)| !l.trim_start().starts_with('}'))
        .filter_map(|(_, l)| {
            let t = l.trim().trim_end_matches(',');
            (!t.is_empty()
                && t.chars().all(|c| c.is_alphanumeric())
                && t.chars().next()?.is_uppercase())
            .then(|| t.to_string())
        })
        .collect()
}

/// One line per `(pack, factor)` when the packs do not agree on ONE factor.
fn single_factor_offenders(factors: &[(String, Option<f32>)]) -> Vec<String> {
    let distinct: BTreeSet<String> = factors.iter().map(|(_, f)| format!("{f:?}")).collect();
    if distinct.len() <= 1 {
        return Vec::new();
    }
    factors
        .iter()
        .map(|(pack, f)| format!("{pack}: `disabled.opacity` = {f:?} — expected the ONE stock disabled factor; the stock packs carry {} different ones ({})", distinct.len(), distinct.iter().cloned().collect::<Vec<_>>().join(" / ")))
        .collect()
}

#[test]
fn every_stock_disabled_slot_uses_one_factor() {
    let mut factors: Vec<(String, Option<f32>)> = Vec::new();
    for (mode, theme) in [
        ("light", brand_a()),
        ("dark", with_mode_flipped(&brand_a())),
    ] {
        for (pack, call) in SLOT_PACKS {
            for (variant, _ground, slots) in call(&theme) {
                let f = slots.disabled.as_ref().and_then(|s| s.opacity);
                factors.push((format!("defaults::{pack}({variant}) [{mode}]"), f));
            }
        }
    }
    let offenders = single_factor_offenders(&factors);
    assert!(
        offenders.is_empty(),
        "the stock packs disagree on the disabled dim (finding U3 — one \
         `defaults::disabled_opacity(theme)` in every stock `disabled` slot):\n  {}",
        offenders.join("\n  ")
    );
}

#[test]
fn control_slot_pack_table_is_complete_and_the_factor_detector_discriminates() {
    let source = defaults_source();
    let table: BTreeSet<String> = SLOT_PACKS.iter().map(|(n, _)| n.to_string()).collect();
    assert_eq!(
        public_slot_packs(&source),
        table,
        "`SLOT_PACKS` must list every `pub fn … -> StyleSlots` of defaults.rs"
    );
    let variants: Vec<String> = BUTTON_VARIANTS.iter().map(|v| format!("{v:?}")).collect();
    assert_eq!(
        enum_variants(&source, "ButtonVariant"),
        variants,
        "`BUTTON_VARIANTS` must list every variant"
    );
    let synthetic = "pub fn a_slots(\n    t: &Theme,\n) -> StyleSlots {\n}\nfn private_slots() -> StyleSlots {}\npub fn ink(t: &Theme) -> Color {}\n// pub fn c_slots() -> StyleSlots {}\n";
    assert_eq!(
        public_slot_packs(synthetic),
        BTreeSet::from(["a_slots".to_string()])
    );
    let f = |v: &[Option<f32>]| {
        v.iter()
            .enumerate()
            .map(|(i, f)| (format!("p{i}"), *f))
            .collect::<Vec<_>>()
    };
    assert!(single_factor_offenders(&f(&[Some(0.4), Some(0.4)])).is_empty());
    assert_eq!(
        single_factor_offenders(&f(&[Some(0.4), Some(0.5)])).len(),
        2
    );
    assert_eq!(
        single_factor_offenders(&f(&[Some(0.4), None])).len(),
        2,
        "an unset slot is a second mechanism"
    );
}

/// Inline disabled factors in one file's production lines, as `line: what`.
fn inline_disabled_dims(lines: &[(usize, String)]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, (no, code)) in lines.iter().enumerate() {
        let lower = code.to_lowercase();
        if let Some(at) = code.find("const ") {
            let name: String = code[at + 6..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if name.contains("DISABLED")
                && ["ALPHA", "OPACITY", "DIM"].iter().any(|k| name.contains(k))
            {
                let value = code
                    .split('=')
                    .nth(1)
                    .unwrap_or("")
                    .trim()
                    .trim_end_matches(';');
                out.push(format!(
                    "{no}: private disabled constant `{name}` = {value}"
                ));
            }
        }
        if !(lower.contains("disabled") && lower.contains("if ")) {
            continue;
        }
        let window: String = lines[i..(i + 5).min(lines.len())]
            .iter()
            .map(|(_, l)| l.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let window: String = window.split_whitespace().collect::<Vec<_>>().join(" ");
        let Some(after_if) = window.to_lowercase().find("disabled").map(|p| &window[p..]) else {
            continue;
        };
        let Some(open) = after_if.find("{ 0.") else {
            continue;
        };
        let literal: String = after_if[open + 2..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '_')
            .collect();
        let rest = &after_if[open + 2 + literal.len()..];
        if rest.trim_start().starts_with("} else { 1.0 }")
            || rest.trim_start().starts_with("} else { 1. }")
        {
            out.push(format!(
                "{no}: inline disabled factor `if …disabled… {{ {literal} }} else {{ 1.0 }}`"
            ));
        }
    }
    out
}

#[test]
fn no_widget_hard_codes_its_disabled_dim() {
    let mut offenders = Vec::new();
    for file in all_source_files() {
        if file == "pseudo_state_paint.rs" {
            continue; // the ONE home of the disabled dim
        }
        let text = std::fs::read_to_string(widgets_src().join(&file)).unwrap();
        offenders.extend(
            inline_disabled_dims(&production_lines(&text))
                .into_iter()
                .map(|l| format!("{file}:{l}")),
        );
    }
    assert!(
        offenders.is_empty(),
        "{} hard-coded disabled dim(s) outside `pseudo_state_paint.rs` (finding U3 — a widget \
         dims through its `disabled` slot / `with_disabled_dim_layer`, which reads the ONE stock \
         factor; it never owns a literal):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn control_inline_disabled_dim_reader() {
    let hits = |src: &str| inline_disabled_dims(&production_lines(src));
    assert_eq!(hits("let o = if disabled { 0.5 } else { 1.0 };\n").len(), 1);
    assert_eq!(
        hits("let o = if self.is_disabled.get() {\n    0.35\n} else {\n    1.0\n};\n"),
        vec!["1: inline disabled factor `if …disabled… { 0.35 } else { 1.0 }`".to_string()]
    );
    assert_eq!(hits("const DISABLED_INK_ALPHA: u8 = 128;\npub(crate) const DISABLED_CHROME_OPACITY: f32 = 0.6;\n").len(), 2);
    assert!(
        hits("// let o = if disabled { 0.5 } else { 1.0 };\n").is_empty(),
        "comment-blind"
    );
    assert!(hits("let o = if hovered { 0.5 } else { 1.0 };\nlet d = slots.disabled.opacity;\nconst DISABLED_LABEL: &str = \"x\";\n").is_empty());
    assert!(hits("fn f() {}\n#[cfg(test)]\nmod tests {\n    fn t() { let o = if disabled { 0.5 } else { 1.0 }; }\n}\n").is_empty(), "test-module-blind");
}

/// One widget's measured disabled dim: effective alpha (colour alpha × the
/// enclosing layers) of the disabled frame over the enabled one.
#[derive(Debug, Clone, PartialEq)]
struct Dim {
    name: String,
    /// The largest-area fill present (same kind + rect) in both frames.
    fill: Option<f32>,
    /// Every keyed label present in both frames.
    labels: Vec<(String, f32)>,
    /// A disabled op sits in a dimming layer AND lowered its own colour alpha.
    double: bool,
}

fn effective(rgba: u32, layer: u32) -> f32 {
    (rgba & 0xFF) as f32 / 255.0 * layer as f32 / 1000.0
}

fn measure_dim(name: &str, on: &Shot, off: &Shot) -> Dim {
    let mut fills: Vec<&Op> = on
        .ops
        .iter()
        .filter(|o| !o.is_stroke() && (o.rgba & 0xFF) > 0)
        .collect();
    fills.sort_by_key(|o| std::cmp::Reverse(o.area()));
    let pair = fills.iter().find_map(|a| {
        off.ops
            .iter()
            .find(|b| b.kind == a.kind && b.rect == a.rect)
            .map(|b| (**a, *b))
    });
    let inks: Vec<(&String, LabelInk, LabelInk)> = on
        .labels
        .iter()
        .filter_map(|(t, a)| off.labels.get(t).map(|b| (t, *a, *b)))
        .filter(|(_, a, _)| a.0 & 0xFF > 0)
        .collect();
    let double_fill =
        pair.is_some_and(|(a, b)| b.layer < a.layer && (b.rgba & 0xFF) < (a.rgba & 0xFF));
    Dim {
        name: name.to_string(),
        fill: pair.map(|(a, b)| effective(b.rgba, b.layer) / effective(a.rgba, a.layer)),
        labels: inks
            .iter()
            .map(|(t, a, b)| ((*t).clone(), effective(b.0, b.1) / effective(a.0, a.1)))
            .collect(),
        double: double_fill
            || inks
                .iter()
                .any(|(_, a, b)| b.1 < a.1 && (b.0 & 0xFF) < (a.0 & 0xFF)),
    }
}

/// The modal LABEL factor (to 0.01) over the roster.
fn modal_factor(dims: &[Dim]) -> Option<f32> {
    let mut tally: BTreeMap<i32, usize> = BTreeMap::new();
    for (_, r) in dims.iter().flat_map(|d| &d.labels) {
        *tally.entry((r * 100.0).round() as i32).or_insert(0) += 1;
    }
    tally
        .into_iter()
        .max_by_key(|(k, n)| (*n, -*k))
        .map(|(k, _)| k as f32 / 100.0)
}

fn dim_offenders(dims: &[Dim]) -> Vec<String> {
    let Some(modal) = modal_factor(dims) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for d in dims {
        for (text, r) in d.labels.iter().filter(|(_, r)| (r - modal).abs() > 0.02) {
            out.push(format!(
                "{}: disabled label {text:?} keeps {r:.2} of its enabled ink alpha (colour alpha × \
                 dimming layers) — expected {modal:.2}, the factor most roster labels dim by: \
                 one disabled mechanism, one factor",
                d.name
            ));
        }
        if d.double {
            out.push(format!(
                "{}: double-dimmed — the disabled frame lowers a colour's own alpha INSIDE a \
                 dimming layer (layer × colour), so its parts fade by different amounts",
                d.name
            ));
        }
    }
    out
}

fn roster_dims() -> Vec<Dim> {
    on_main(|| {
        setup();
        let theme = brand_a();
        roster()
            .iter()
            .filter_map(|case: &Case| {
                let off = stage(&theme, None, case.build_disabled?).capture();
                Some(measure_dim(
                    case.name,
                    &stage(&theme, None, case.build).capture(),
                    &off,
                ))
            })
            .collect()
    })
}

/// The LABEL is the part every disabled control dims, so its factor is the
/// sound comparison: every keyed label must fade by the roster's modal factor,
/// and nothing may fade twice. The dominant FILL is report-only
/// ([`report_disabled_factors`]): whether a disabled trigger's surface fades
/// at all is a per-widget design choice no contract rules on yet.
#[test]
fn a_disabled_widget_is_dimmed_by_exactly_one_layer_or_factor() {
    let offenders = dim_offenders(&roster_dims());
    assert!(
        offenders.is_empty(),
        "{} disabled label(s) do not fade by the one factor (finding U3):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn report_disabled_factors() {
    let dims = roster_dims();
    eprintln!(
        "\n── disabled ÷ enabled effective alpha per widget (modal label factor {:?}) ──",
        modal_factor(&dims)
    );
    eprintln!("{:<22}{:<16}labels", "", "dominant fill");
    for d in &dims {
        let labels: Vec<String> = d
            .labels
            .iter()
            .map(|(t, r)| format!("{t:?} {r:.2}"))
            .collect();
        let fill = d
            .fill
            .map(|r| format!("{r:.2}"))
            .unwrap_or_else(|| "—".into());
        eprintln!(
            "{:<22}{:<16}{}{}",
            d.name,
            fill,
            labels.join(", "),
            if d.double { "  DOUBLE" } else { "" }
        );
    }
}

#[test]
fn control_disabled_factor_measurement() {
    on_main(|| {
        setup();
        let theme = brand_a();
        let dim = |name: &str, on: fn() -> Box<dyn Widget>, off: fn() -> Box<dyn Widget>| {
            measure_dim(
                name,
                &stage(&theme, None, on).capture(),
                &stage(&theme, None, off).capture(),
            )
        };
        let layer = dim(
            "Layer",
            synth!(Synth::DimLayer(false)),
            synth!(Synth::DimLayer(true)),
        );
        let alpha = dim(
            "Alpha",
            synth!(Synth::DimAlpha(false)),
            synth!(Synth::DimAlpha(true)),
        );
        let double = dim(
            "Double",
            synth!(Synth::DimDouble(false)),
            synth!(Synth::DimDouble(true)),
        );
        assert!(
            (layer.fill.unwrap() - 0.5).abs() < 0.005 && !layer.double,
            "{layer:?}"
        );
        assert!(
            (alpha.fill.unwrap() - 0.302).abs() < 0.005 && !alpha.double,
            "{alpha:?}"
        );
        assert!(
            (double.fill.unwrap() - 0.151).abs() < 0.005 && double.double,
            "{double:?}"
        );
        // The label lane, on a real control: Button dims label and fill alike.
        let button = dim(
            "Button",
            || Box::new(openapp_widgets::button("OK")),
            || Box::new(openapp_widgets::button("OK").disabled(true)),
        );
        assert_eq!(button.labels.len(), 1, "{button:?}");
        assert!(
            (button.labels[0].1 - button.fill.unwrap()).abs() < 0.005 && button.labels[0].1 < 0.9,
            "{button:?}"
        );
    });
    let d = |name: &str, r: f32, double: bool| Dim {
        name: name.into(),
        fill: None,
        labels: vec![("L".into(), r)],
        double,
    };
    let dims = [
        d("A", 0.5, false),
        d("B", 0.5, false),
        d("C", 0.51, false),
        d("Odd", 0.4, false),
        d("Twice", 0.5, true),
    ];
    assert_eq!(modal_factor(&dims), Some(0.5));
    let off = dim_offenders(&dims);
    assert_eq!(off.len(), 2, "{off:?}");
    assert!(
        off[0].starts_with("Odd:")
            && off[0].contains("0.40")
            && off[1].starts_with("Twice: double-dimmed"),
        "{off:?}"
    );
    assert!(
        dim_offenders(&dims[..3]).is_empty(),
        "labels within 0.02 of one factor are clean"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. LITERAL RADII (U5) — source arm beside `radius_ramp_reaches_every_rounded_rect`
// ─────────────────────────────────────────────────────────────────────────────

/// `(call, index of its radius argument)`.
const RADIUS_ARGS: &[(&str, usize)] = &[
    ("fill_rrect(", 1),
    ("stroke_rrect(", 1),
    ("clip_rrect(", 1),
    ("content_clip(", 1),
    ("resolve_corner_radius(", 0),
    ("paint_box(", 3),
    ("paint_box_with_border(", 3),
    // `SurfaceChrome::radius(default)` and a `Style { corner_radius: Some(..) }` default.
    ("radius(", 0),
    ("corner_radius: Some(", 0),
];

/// Top-level arguments of the call whose `(` is at `open`.
fn call_args(text: &str, open: usize) -> Vec<String> {
    let (mut depth, mut args, mut cur) = (0i32, Vec::new(), String::new());
    for c in text[open..].chars() {
        match c {
            '(' | '[' | '{' => {
                depth += 1;
                if depth > 1 {
                    cur.push(c);
                }
            }
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    args.push(cur.trim().to_string());
                    return args;
                }
                cur.push(c);
            }
            ',' if depth == 1 => args.push(std::mem::take(&mut cur).trim().to_string()),
            _ => cur.push(c),
        }
    }
    Vec::new()
}

fn float_literal(arg: &str) -> Option<f32> {
    let t = arg.trim_end_matches("_f32").trim_end_matches("f32");
    (!t.is_empty()
        && t.chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '_'))
    .then(|| t.replace('_', "").parse().ok())
    .flatten()
}

/// Literal / private-const radius arguments in one file, as `line: what`.
fn literal_radii(lines: &[(usize, String)]) -> Vec<String> {
    let text: String = lines.iter().map(|(_, l)| format!("{l}\n")).collect();
    let consts: BTreeMap<String, f32> = lines
        .iter()
        .filter_map(|(_, l)| {
            let decl = &l[l.find("const ")? + 6..];
            let (name, value) = (
                decl.split(':').next()?.trim(),
                decl.split('=').nth(1)?.trim().trim_end_matches(';'),
            );
            Some((name.to_string(), float_literal(value)?))
        })
        .collect();
    let mut out = BTreeSet::new();
    for (call, index) in RADIUS_ARGS {
        for (at, _) in text.match_indices(call) {
            let before = &text[..at];
            let is_ident_tail = before
                .chars()
                .last()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
            if is_ident_tail || before.trim_end().ends_with("fn") {
                continue; // a longer name (`xfill_rrect(`) or the definition itself
            }
            let Some(arg) = call_args(&text, at + call.len() - 1).get(*index).cloned() else {
                continue;
            };
            let line = lines[before.matches('\n').count()].0;
            let name = call.trim_end_matches('(');
            if let Some(v) = float_literal(&arg).filter(|v| *v != 0.0) {
                out.insert((
                    line,
                    format!("{line}: `{name}` takes the literal radius {v:?}"),
                ));
            } else if let Some(v) = consts
                .get(&arg)
                .filter(|v| **v != 0.0 && (arg.contains("RADIUS") || arg.contains("CORNER")))
            {
                out.insert((
                    line,
                    format!("{line}: `{name}` takes the private const radius `{arg}` = {v:?}"),
                ));
            }
        }
    }
    out.into_iter().map(|(_, l)| l).collect()
}

#[test]
fn widget_paint_passes_no_literal_corner_radius() {
    let mut offenders = Vec::new();
    for file in all_source_files() {
        let text = std::fs::read_to_string(widgets_src().join(&file)).unwrap();
        offenders.extend(
            literal_radii(&production_lines(&text))
                .into_iter()
                .map(|l| format!("{file}:{l}")),
        );
    }
    assert!(
        offenders.is_empty(),
        "{} rounded-rect radius argument(s) are a literal or a private `*RADIUS*` / `*CORNER*` \
         const (finding U5 — read a named `theme.radius` step; a geometric radius such as \
         `h / 2.0` is not flagged, and `0.0` is a square corner):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn control_literal_radius_reader() {
    let hits = |src: &str| literal_radii(&production_lines(src));
    assert_eq!(
        hits("p.fill_rrect(r, 6.0, &x);\n"),
        vec!["1: `fill_rrect` takes the literal radius 6.0".to_string()]
    );
    assert_eq!(hits("ctx.painter\n    .stroke_rrect(\n        Rect::new(a, b, c, d),\n        4.0_f32,\n        &x,\n        &s,\n    );\n").len(), 1, "multi-line, nested parens");
    assert_eq!(
        hits("const PILL_RADIUS: f32 = 4.0;\nfn paint() { p.clip_rrect(r, PILL_RADIUS); }\n"),
        vec!["2: `clip_rrect` takes the private const radius `PILL_RADIUS` = 4.0".to_string()]
    );
    assert_eq!(hits("let r = style.resolve_corner_radius(4.0);\nlet c = s.content_clip(b, 6.0, border);\ns.paint_box(ctx, b, &f, 3.0);\n").len(), 3);
    assert_eq!(hits("const R_CORNER: f32 = 10.0;\nlet r = self.panel.radius(R_CORNER);\nlet s = Style { corner_radius: Some(14.0), ..d };\n").len(), 2);
    let clean = "p.fill_rrect(r, h / 2.0, &x);\np.fill_rrect(r, r.size.height * 0.5, &x);\n\
                 p.fill_rrect(r, ctx.app_theme().radius.md, &x);\np.fill_rrect(r, 0.0, &x);\n\
                 p.fill_rrect(r, radius, &x);\nconst THUMB_RADIUS: f32 = 6.0;\np.fill_circle(c, THUMB_RADIUS, &x);\n\
                 // p.fill_rrect(r, 6.0, &x);\nfn fill_rrect(&mut self, r: Rect, radius: f32) {}\n";
    assert!(
        hits(clean).is_empty(),
        "geometric / token / zero / variable radii pass: {:?}",
        hits(clean)
    );
    assert!(
        hits("#[cfg(test)]\nmod tests {\n    fn t() { p.fill_rrect(r, 6.0, &x); }\n}\n").is_empty(),
        "test-module-blind"
    );
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
