//! phase5.3 p5-3-05 — **B3 compile-FAIL fixture**: a `RebuildCtx` cannot be
//! minted outside `Runtime::drain_reactive_rebuilds`, so a rebuild from a
//! `paint`/`layout`/dispatch body is a COMPILE-TIME impossibility (PLAN §2.1 /
//! Design-3's structural win — NOT a runtime convention).
//!
//! This is the GREEN `compile_fail` rejection-proof form (the `trybuild` use the
//! user ruled IS legitimate, AP#15 feedback 2026-06-14): it ships GREEN — the
//! fixture compile-fails as expected — once the seam lands. Driven by
//! `t.compile_fail(...)` in `tests/behav_p5_3_rebuildctx_compile_fail.rs`.
//!
//! The type is re-exported so downstream rebuild callbacks can name it.
//! Its constructor `RebuildCtx::new` remains `pub(crate)`: only the runtime
//! drain owns the authority to mint this arena-mutation handle. A foreign
//! crate (this fixture is one) must fail at the constructor's visibility.
//! Making that constructor public would turn this `.compile_fail` into an
//! unexpected PASS, which `trybuild` reports as a failure.

use openapp_geo::WidgetId;
use openapp_platform::WindowId;
use openapp_widget::{PaintCtx, Renderable, Runtime};

struct EvilPainter;

impl Renderable for EvilPainter {
    fn paint(&self, _ctx: &mut PaintCtx<'_>, _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
        // A widget must NOT be able to trigger a rebuild from `paint`. The ONLY
        // arena-mutation handle is `RebuildCtx`, and it can only be minted inside
        // the Step-5 drain. The constructor call below MUST fail to compile:
        let mut rt = Runtime::new(WindowId::MAIN);
        let _ctx = openapp_widget::RebuildCtx::new(&mut rt, &mut Vec::<WidgetId>::new());
        let _ = &_ctx;
    }
}

fn main() {
    let _w = EvilPainter;
}
