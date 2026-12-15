//! P4.21 #D9-2 seam — Badge default background follows the theme
//! cascade.
//!
//! # Defect (pre-fix)
//!
//! `crates/openapp-widgets/src/badge.rs:327-329`:
//! ```ignore
//! pub fn resolved_background(&self) -> Color {
//!     self.color.unwrap_or(palette::DESTRUCTIVE_FILL_LIGHT)
//! }
//! ```
//! Call site `badge.rs:441` reads `self.resolved_background()` from
//! within `Badge::paint(...)` despite `ctx.theme` being in scope. A
//! dark-mode Badge with no `.color()` / `.severity()` override paints
//! the LIGHT-theme red `#FF3B30` against the dark backdrop. The module
//! rustdoc Class E #25 claim is empirically falsified.
//!
//! # Mechanism witness
//!
//! Paint a `Badge::count(5)` (no color/severity override) under the stock
//! light theme AND under a BRANDED theme whose `error` role differs, and
//! inspect the recorded `FillRrect` paint color on each. Post-fix each pill
//! is its painting theme's `error` role; pre-fix both paths returned one
//! hardcoded red → identical colors → RED.
//!
//! # theme-roles update — the default badge IS the `error` role
//!
//! P4.12.13 had darkened the default pill to badge-local reds
//! (`BADGE_DESTRUCTIVE_FILL_*`) because the stock `error` failed AA under a
//! white glyph. theme-roles moved the stock `error` pairs to measured AA
//! values (light #C80014 / white, dark #FF8A80 / black) and deleted the
//! badge-local pair. The witness contrasts stock vs BRANDED — "follows the
//! theme" means a branded `error` repaints the pill — and pins both stock
//! pills to their role.

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_21_D9_2_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=mechanism-witness;
//   mechanism=Badge default fill reads the painting theme's `error` role
//   (ctx.app_theme()); pre-fix a hardcoded light red in every theme.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{PaintCtx, Renderable, WidgetArena};
use openapp_widgets::Badge;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 32.0,
        height: 16.0,
    },
};

/// Paint `badge` under `theme`'s cascade root and return the first
/// `FillRrect`-with-`Paint::Solid` color recorded by the mock painter.
fn paint_and_extract_pill_color(badge: &Badge, theme: &Theme) -> Color {
    let computed = ComputedStyle::from_theme(theme);
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(4242).unwrap());
    let mut painter = MockPainter::new();
    {
        let mut ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            computed.clone(),
            1.0,
            widget_id,
            &arena,
        );
        // P5.7 p57-10 HARNESS ATTACH (D8b): Badge's default-fill light/dark
        // discriminator now reads the AUTHORITATIVE mode
        // (`ctx.app_theme().is_dark()`) instead of the eradicated luminance
        // GUESS over the cascaded background, so feed the resolved `Theme`
        // (already in scope) to paint.
        ctx = ctx.with_app_theme(std::rc::Rc::new(theme.clone()));
        badge.paint(&mut ctx, BOUNDS);
    }
    for call in &painter.calls {
        if let PaintCall::FillRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            return *c;
        }
    }
    panic!(
        "expected at least one FillRrect call from Badge::paint; got {:?}",
        painter.calls
    );
}

#[test]
fn seam_p4_21_d9_2_badge_default_color_follows_the_painting_theme() {
    // AP#15 BINDING revert env-marker.
    if std::env::var("OPENAPP_P4_21_D9_2_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_21_D9_2_REVERT=1 — diagnostic revert active");
    }

    const BRAND_ERROR: Color = Color::rgb(0x12, 0x34, 0x56);
    let (light_color, dark_color, brand_color) = on_main(|| {
        // Default Badge — count(5), no `.color(...)` / `.severity(...)`
        // override. The pill background should be theme-aware per
        // Class E #25 closure.
        let badge = Badge::count(5u32);
        let mut brand = Theme::light();
        brand.error = BRAND_ERROR;
        (
            paint_and_extract_pill_color(&badge, &Theme::light()),
            paint_and_extract_pill_color(&badge, &Theme::dark()),
            paint_and_extract_pill_color(&badge, &brand),
        )
    });

    // Load-bearing assertion — a branded `error` repaints the default pill.
    // Pre-fix the paint body returned one hardcoded red regardless of the
    // theme; both paths produced the same color.
    assert_ne!(
        light_color, brand_color,
        "P4.21 #D9-2: default-color Badge::count(5) must follow the painting \
         theme's `error` role. Got stock={light_color:?} \
         branded={brand_color:?}."
    );
    assert_eq!(brand_color, BRAND_ERROR);

    // Guard assertions — the stock pills ARE the stock `error` role's badge
    // fill (owner-look: `defaults::badge_fill`, the red darkened for the 11px
    // glyph). The branded red above already clears it, so it paints as is.
    assert_eq!(
        light_color,
        openapp_style::defaults::badge_fill(&Theme::light()),
        "under Theme::light() the default Badge pill is the `error` role's badge fill"
    );
    assert_eq!(
        dark_color,
        openapp_style::defaults::badge_fill(&Theme::dark()),
        "under Theme::dark() the default Badge pill is the `error` role's badge fill"
    );
}
