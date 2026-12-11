//! **w7 — a scoped font size cascades scale-NEUTRALLY; the accessibility
//! `text_scale` multiplies EXACTLY ONCE (`SPEC.md` §Witness plan w7 / §Q7).**
//!
//! Inside a `with_theme` scope whose body font size is 20pt, a leaf THREE levels
//! deep reads `ctx.theme.font_size == 20.0` — NOT `20·2^3` (the compounding bug
//! a text-scaling structural cascade would produce) and NOT the window default
//! (14pt). Applying the single widget-body `cascade_with_accessibility`
//! (`text_scale = 2.0`) then yields `40.0` — exactly one multiply, NOT `20`
//! (scale never applied) and NOT `320` (scale applied per structural level).
//!
//! # Band-aid immunity
//!
//! The observable is the REAL `ctx.theme.font_size` a production paint body
//! consumes at depth 3, captured into a spy cell — a struct-field VALUE read on
//! the paint path. The scope re-roots the structural cascade at its UNSCALED
//! `ScopedTheme.root` (SPEC §Q7); the depth-3 read proves both the channel-1
//! re-root (20, not the window 14) AND the scale-neutrality of the bare
//! per-node cascade (20, not 160). The single `cascade_with_accessibility`
//! (the widget-body multiply) is applied by the probe once → 40.
//!
//! # RED-first (pre-bracket) evidence
//!
//! Authored before the `paint_subtree` scope bracket existed: with the bracket
//! absent the depth-3 probe reads the WINDOW font (14.0), not the scoped 20.0,
//! so `scoped_font_scales_exactly_once` fails at the `raw == 20.0` assertion.
//!
//! # AP#18 (revert-replay)
//!
//! - Reverting the channel-1 half of the `paint_subtree` bracket (cascade from
//!   `parent_computed` instead of the scope's `root`) re-REDs
//!   `scoped_font_scales_exactly_once`: the probe reads the window 14pt.
//! - Were the structural per-node cascade to multiply by `text_scale` (the
//!   CASCADE-TEXTSCALE bug the bare `cascade` prevents), the depth-3 `raw` would
//!   be `20·2^3 = 160`, not 20 — this witness pins the neutrality positively.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::SignalRuntime;
use openapp_style::{
    cascade_with_accessibility, AccessibilityPreferences, ComputedStyle, Style, Theme, ThemeSpec,
};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{container, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 240.0,
    height: 160.0,
};

const SCOPED_FONT: f32 = 20.0;
const TEXT_SCALE: f32 = 2.0;

/// A leaf probe recording the raw structural-cascade `ctx.theme.font_size` it
/// consumes (the UNSCALED inherited body size), then drawing a fill so the body
/// is genuine paint output.
struct FontProbe {
    raw: Rc<Cell<Option<f32>>>,
}

impl Renderable for FontProbe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.raw.set(Some(ctx.theme.font_size));
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(ctx.theme.ink(ctx.app_theme())));
    }
}

impl Widget for FontProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "W7FontProbe"
    }

    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                Size {
                    width: 30.0,
                    height: 18.0,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// A scope spec whose body font size is [`SCOPED_FONT`] (a light-family theme
/// with `font_size_body` overridden).
fn scoped_font_spec() -> ThemeSpec {
    let mut t = Theme::light();
    t.type_scale.body = SCOPED_FONT;
    ThemeSpec::from(t)
}

#[test]
fn scoped_font_scales_exactly_once() {
    let raw = on_main(|| {
        let raw: Rc<Cell<Option<f32>>> = Rc::new(Cell::new(None));
        // Depth-3 nesting inside the scope: scope → container → container →
        // container → probe (three styleless structural levels below the scope
        // root — the bare per-node cascade must carry 20pt through unchanged).
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x70007).unwrap()));
        // phase7.3 — construction is SESSION-ONLY (ADR §3.1): build under
        // the runtime's ambient build scope, then insert.
        let tree = runtime.scope_run(|| {
            with_theme(
                scoped_font_spec(),
                container().body(container().body(container().body(FontProbe {
                    raw: Rc::clone(&raw),
                }))),
            )
        });
        let (root, _h) = runtime.insert_dyn_scoped(Box::new(tree));
        runtime.set_root(root);
        runtime.layout(VIEWPORT);
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        drop(runtime);
        SignalRuntime::flush();

        raw.get()
            .expect("w7: the depth-3 FontProbe must have painted (recorded a font size)")
    });

    // (1) Scale-NEUTRAL structural cascade at depth 3 — the scoped 20pt, NOT the
    //     window 14pt (channel-1 re-root) and NOT 20·2^3 (no compounding).
    assert_eq!(
        raw,
        SCOPED_FONT,
        "w7: a leaf 3 levels deep inside a font-20 scope must read ctx.theme\
         .font_size == {SCOPED_FONT}. Got {raw}. If {win} it read the WINDOW font \
         (channel-1 re-root missing / reverted — AP#18); if 160 the structural \
         cascade compounded text_scale per level (the CASCADE-TEXTSCALE bug).",
        win = Theme::light().font_size_body(),
    );

    // (2) The single widget-body accessibility multiply → 40.0 exactly, NOT 20
    //     (scale never applied) and NOT 320 (per-level).
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = TEXT_SCALE;
    let scaled = cascade_with_accessibility(
        &{
            let mut root = ComputedStyle::from_theme(&Theme::light());
            root.font_size = raw;
            root
        },
        &Style::default(),
        prefs,
    )
    .font_size;
    assert_eq!(
        scaled,
        SCOPED_FONT * TEXT_SCALE,
        "w7: applying the SINGLE widget-body cascade_with_accessibility \
         (text_scale {TEXT_SCALE}) to the scoped 20pt must yield exactly \
         {expected}, not {SCOPED_FONT} (scale never applied) and not \
         {compounded} (applied per structural level).",
        expected = SCOPED_FONT * TEXT_SCALE,
        compounded = SCOPED_FONT * TEXT_SCALE * TEXT_SCALE * TEXT_SCALE,
    );
}
