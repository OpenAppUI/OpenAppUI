//! Zero-dependency geometric primitives for OpenApp.
//!
//! This crate sits at the very bottom of the framework's dependency graph:
//! it depends on nothing, and every layout / paint / interaction crate above
//! it consumes its types. Keeping the dep tree at zero is load-bearing — a
//! third-party dep here would propagate into every other `openapp-*` crate.
//!
//! All coordinates are `f32`. Pixel positions are in **logical** units
//! (pre-`scale_factor`); the runtime applies the device scale factor at
//! paint time.
//!
//! # Public types
//!
//! - [`Point`] — a 2D logical-pixel coordinate.
//! - [`Size`] — a width/height pair.
//! - [`Rect`] — an axis-aligned rectangle (`origin` + `size`).
//! - [`Insets`] — top/right/bottom/left padding-style edge offsets.
//! - [`BoxConstraints`] — a `[min, max]` size range used by the layout pass.
//! - [`Affine`] — a 2x3 affine transform matrix used by paint and by
//!   transform-aware hit testing.
//! - [`Orientation`] — the horizontal/vertical axis selector (the axis a
//!   widget arranges itself along, or a hairline rule runs along).
//! - [`CursorIcon`] — the cross-platform cursor-shape vocabulary, hosted here
//!   so the style and platform layers share one canonical type.
//! - [`MemoEq`] / [`ReflexiveEq`] — the **total** equality
//!   `openapp_signals::derived` memoizes on, hosted here (like [`WidgetId`])
//!   because every crate that owns a public value type must be able to name it
//!   to declare that type usable as a `derived` output. See the
//!   [`memo_eq`] module docs for why it is not in `openapp-signals`.
//!
//! # Float comparison
//!
//! Where a float comparison is unavoidable (`Affine::is_identity`,
//! `Affine::invert` determinant check) the crate uses a private
//! `EPSILON = 1e-6` tolerance and a magnitude-relative comparison helper.
//! There is intentionally no `approx` crate dependency.
//!
//! # Discipline
//!
//! - No `unsafe` (enforced by `#![forbid(unsafe_code)]`).
//! - No allocations — every public type is `Copy` and lives on the stack.
//! - No third-party runtime dependencies. The `[dev-dependencies]` block
//!   carries `proptest` for the property-test suite only; it does not
//!   propagate to downstream crates.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]

/// Workspace-only plumbing — OUTSIDE semver (see the module docs).
#[doc(hidden)]
pub mod __private;
mod affine;
mod alignment;
mod box_insets;
mod constraints;
mod cursor;
mod flex;
mod insets;
mod locale;
pub mod memo_eq;
mod orientation;
pub mod platform;
mod rect;
mod scroll_thumb;
mod size;
pub mod space;
mod widget_id;

/// The widget runtime's minting door — workspace-only, OUTSIDE semver.
///
/// A [`WidgetId`] is minted by the widget arena and nowhere else; this crate
/// sits below the arena, so the arena reaches the constructor through this
/// `#[doc(hidden)]` module, which the umbrella never re-exports. Every file
/// whose production code calls it is registered, with the provenance of its
/// raw value, in `tests/misc_13/widget_id_mint_sites.txt`; a call from any
/// other file is RED (`tests/misc_13/conf_api_panic_contracts.rs`, twin
/// `cargo xtask audit-api-shape`). Tests build fixture ids through the
/// `__test-support` door `WidgetId::from_raw` instead (api-h3 lane P, A35).
#[doc(hidden)]
pub mod __runtime {
    use core::num::NonZeroU64;

    /// The id for a raw value the arena minted (its allocator's counter, or a
    /// value the runtime wrote out with [`WidgetId::raw`](crate::WidgetId::raw)
    /// and reads back).
    pub fn widget_id(raw: NonZeroU64) -> crate::WidgetId {
        crate::WidgetId::mint(raw)
    }
}

pub use affine::Affine;
pub use alignment::Alignment;
pub use box_insets::BoxInsets;
pub use constraints::BoxConstraints;
// A2-09 — the SSOT numeric sanitizers + grid-limit constants the layout/paint
// crates share.
pub use constraints::{
    finite_or, finitize_for_clamp, finitize_keep_inf, finitize_length, grid_limits,
};
pub use cursor::CursorIcon;
pub use flex::{AlignItems, FlexDirection, JustifyContent};
pub use insets::{ContentInsets, Insets};
pub use locale::{HorizontalKey, LayoutDirection, Locale, ParseLocaleError};
pub use memo_eq::{MemoEq, ReflexiveEq};
pub use orientation::Orientation;
pub use platform::Platform;
/// A point in native window coordinates at the platform input boundary.
/// This is the [`space::Point<space::Window>`] spelling; recipient-local
/// coordinates use an explicit frame conversion rather than this alias.
pub type Point = space::Point<space::Window>;
/// A rectangle in native window coordinates for viewport, popup and damage
/// boundaries. This aliases [`space::Rect<space::Window>`]; committed widget
/// allocations and local drawing regions retain their distinct space markers.
pub type Rect = space::Rect<space::Window>;
pub use rect::RectEdge;
pub use scroll_thumb::ScrollThumb;
pub use size::{fit_intrinsic_size, Size};
pub use widget_id::WidgetId;

/// Float tolerance used by all geometric comparisons in this crate.
///
/// Private — exposed via helper functions on each type, not as a free
/// constant. Set to `1e-6`, which gives ~6 decimal digits of slack — well
/// inside the precision of `f32` for screen-scale coordinates.
const EPSILON: f32 = 1e-6;

/// Magnitude-relative float comparison.
///
/// Returns true when `a` and `b` agree within `EPSILON` of the larger
/// magnitude. The relative form keeps the comparison meaningful for both
/// pixel-scale (`~1.0`) and content-scale (`~1e4`) inputs without forcing
/// callers to pick a tolerance per call site.
#[inline]
pub(crate) fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() <= EPSILON * (1.0_f32 + a.abs().max(b.abs()))
}

/// Known or proposed dimensions for one measurement. Unknown axes measure intrinsically.
/// Future available-space constraints belong here, not in another callback parameter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct MeasureInput {
    /// The known/proposed width, or an intrinsic width query.
    pub width: Option<f32>,
    /// The known height, including an explicitly taller field.
    pub height: Option<f32>,
}

impl MeasureInput {
    /// The known or proposed `width` and `height`; `None` measures that axis
    /// intrinsically.
    pub const fn new(width: Option<f32>, height: Option<f32>) -> Self {
        MeasureInput { width, height }
    }
}
/// The size and first shaped text baseline produced by one measurement.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Measured {
    /// The leaf's measured intrinsic size.
    pub size: Size,
    /// Logical offset from the node's top, absent for a leaf without text.
    pub first_baseline: Option<f32>,
}

impl Measured {
    /// The measured `size`, with no text baseline.
    pub const fn new(size: Size) -> Self {
        Measured {
            size,
            first_baseline: None,
        }
    }

    /// The first shaped text baseline, as an offset from the top.
    pub fn with_first_baseline(mut self, first_baseline: impl Into<Option<f32>>) -> Self {
        self.first_baseline = first_baseline.into();
        self
    }
}

crate::memo_eq_fields!(MeasureInput { width, height });
crate::memo_eq_fields!(Measured {
    size,
    first_baseline
});

// api-h1-census (public-API policy P6): the auto traits of the value types an
// app stores across threads are pinned here, in the defining crate, so a field
// that drops `Send` / `Sync` (an `Rc`, a `Cell`) fails this crate's build
// instead of silently breaking a downstream app.
const _: () = {
    const fn assert_send_sync<T: Send + Sync + ?Sized>() {}
    assert_send_sync::<Size>();
    assert_send_sync::<Insets>();
    assert_send_sync::<Locale>();
    assert_send_sync::<WidgetId>();
    // Every coordinate space, not only the `Window` aliases.
    #[allow(dead_code)]
    fn in_every_space<S>() {
        assert_send_sync::<space::Point<S>>();
        assert_send_sync::<space::Rect<S>>();
    }
};
