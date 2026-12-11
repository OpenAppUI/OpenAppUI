//! [`FindBarOverlay`] — abstract surface the per-window
//! [`crate::Runtime`] consumes to drive the FindBar without depending
//! on `openapp-widgets`.
//!
//! The concrete `FindBar` widget
//! lives in `openapp-widgets::find_bar` and implements this trait;
//! `Runtime::find_bar` identifies the actual arena-owned Widget; this trait is its controller capability.
//!
//! # Why a trait at this layer
//!
//! `openapp-widget` cannot depend on `openapp-widgets`, so the runtime drives
//! the bar through a trait:
//!
//! - The **trait** lives in `openapp-widget` alongside the
//!   `Runtime` that names it.
//! - The **concrete impl** (`openapp_widgets::FindBar`) lives where
//!   the concrete widget rendering + `Findable` impl blocks live.
//!
//! [`crate::TextModelRegistry`] has the same split (the trait here, an impl in
//! `openapp-text`); [`crate::FindableRegistry`] needs none — it is a plain
//! concrete type in this crate.
//!
//! The trait surface is `openapp_text`-free + `openapp_widgets`-free,
//! so adding it does not introduce a dep cycle.
//!
//! # Test-support shape
//!
//! Three methods are `#[doc(hidden)]` per Q18 __test-support exemption:
//!
//! - [`Self::match_counter_label`] returns the rendered string
//!   (e.g. `"3 of 12"`) for wraparound assertions.
//! - [`Self::current_match_index_for_test`] /
//!   [`Self::match_count_for_test`] expose the underlying numerics
//!   so the `find_bar_navigation_wraps` test can assert on
//!   wrap-around without parsing the rendered label.
//!
//! # Paint and hit-test
//!
//! The FindBar paints in viewport coordinates AFTER the
//! root subtree (z-order: in-canvas overlays paint last so they
//! visually sit on top of widget content) and intercepts hit-tests
//! BEFORE the standard 3-phase walk (so a click on a FindBar button
//! is not stolen by the underlying widget tree). [`crate::Renderable::paint`] +
//! [`Self::hit_test_click`] are the controller and ordinary Widget paths for
//! these two seams: without them the bar's state would change, but no pixels
//! would paint and no click would reach its buttons.

#[cfg(test)]
use openapp_geo::space::Committed;
use openapp_geo::WidgetId;
#[cfg(test)]
type Point = openapp_geo::space::Point<Committed>;
#[cfg(test)]
type Rect = openapp_geo::space::Rect<Committed>;

use crate::arena::WidgetArena;
#[cfg(test)]
use crate::paint::PaintCtx;
#[cfg(test)]
use crate::widget::{Renderable, Widget};

/// **The find-bar control regions (the single geometry key).**
///
/// One variant per logical control the find bar lays out. The concrete
/// `FindBar`'s `compute_region_rect` (in `openapp-widgets`) is the single
/// geometry source both its `paint` and `hit_test_click` read; the
/// [`FindBarOverlay::region_rect_for_test`] seam exposes that SSOT to witnesses
/// keyed by this enum so they read geometry from production, never by mirroring
/// the crate-private layout constants.
///
/// This enum lives in `openapp-widget` (the trait layer) rather than
/// `openapp-widgets` so the trait method's signature can name it (the crate
/// layer order — `openapp-widget` cannot depend on `openapp-widgets`). It is
/// the production geometry key of the concrete bar (its paint and hit-test
/// read `compute_region_rect` by it), so it stays defined in every build, but
/// nothing re-exports it: witnesses name it as `openapp_widget::FindBarRegion`
/// beside the `__test-support`-gated [`FindBarOverlay::region_rect_for_test`].
#[doc(hidden)]
///
/// The replace-only variants ([`Self::ReplaceField`] / [`Self::ReplaceBtn`] /
/// [`Self::ReplaceAllBtn`]) resolve to `None` when `replace_mode == false`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FindBarRegion {
    /// Far-left ▶/▼ disclosure chevron — toggles replace mode.
    Disclosure,
    /// The inset rounded search-field box (focus-ring / caret / query box).
    SearchField,
    /// The dim "N of M" / "No matches" match counter.
    Counter,
    /// Borderless previous-match chevron glyph (‹).
    NavPrev,
    /// Borderless next-match chevron glyph (›).
    NavNext,
    /// Borderless × close glyph.
    Close,
    /// **Replace-mode only.** The inset rounded replace-field box. `None` in
    /// find mode; the second-row field rect in replace mode.
    ReplaceField,
    /// **Replace-mode only.** The "Replace" text button. `None` in find mode.
    ReplaceBtn,
    /// **Replace-mode only.** The "Replace all" text button. `None` in find
    /// mode.
    ReplaceAllBtn,
}

/// Per-window appearance of the built-in FindBar's PARTS, each
/// part ONE kind by what it paints: the panel is a box
/// ([`SurfaceStyle`](crate::SurfaceStyle)); the two fields and the replace
/// buttons are a box AND a text run
/// ([`InkSurfaceStyle`](crate::InkSurfaceStyle) — the text's ink + type size
/// read by measure AND paint); the match counter is a box-less text run
/// ([`LabelStyle`](crate::LabelStyle)). Values are reactive; unset fields
/// keep the presenter's defaults.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct FindBarStyles {
    /// Outer panel (an explicit background replaces its glass material).
    pub panel: crate::SurfaceStyle,
    /// Search input: its capsule, and its query / placeholder text (stock:
    /// the field's ink, Small).
    pub search_field: crate::InkSurfaceStyle,
    /// Replacement input: its capsule, and its query / placeholder text.
    pub replace_field: crate::InkSurfaceStyle,
    /// Replacement action buttons: their capsules, and their labels (stock:
    /// Body).
    pub replace_button: crate::InkSurfaceStyle,
    /// Match counter (stock: its muted ink, Caption).
    pub counter: crate::LabelStyle,
}

impl FindBarStyles {
    /// Set the outer panel part.
    #[must_use]
    pub fn with_panel(mut self, panel: crate::SurfaceStyle) -> Self {
        self.panel = panel;
        self
    }
    /// Set the search input part.
    #[must_use]
    pub fn with_search_field(mut self, search_field: crate::InkSurfaceStyle) -> Self {
        self.search_field = search_field;
        self
    }
    /// Set the replacement input part.
    #[must_use]
    pub fn with_replace_field(mut self, replace_field: crate::InkSurfaceStyle) -> Self {
        self.replace_field = replace_field;
        self
    }
    /// Set the replacement action buttons part.
    #[must_use]
    pub fn with_replace_button(mut self, replace_button: crate::InkSurfaceStyle) -> Self {
        self.replace_button = replace_button;
        self
    }
    /// Set the match counter part.
    #[must_use]
    pub fn with_counter(mut self, counter: crate::LabelStyle) -> Self {
        self.counter = counter;
        self
    }
}

/// Builds the find bar a window opens on ⌘F: called with the window's arena
/// and the find target (the focused findable widget, when there is one), it
/// returns the bar to mount. Hand one to `WidgetApp::with_find_bar`; the
/// framework's own is `find_bar_surface`, and its parts are styled through
/// `WidgetApp::find_bar_styles`.
pub type FindBarFactory = fn(&WidgetArena, Option<WidgetId>) -> Box<dyn crate::Widget>;

/// The runtime's view of a mounted find-bar presenter, returned by
/// [`crate::WidgetInternals::as_find_bar_overlay`].
///
/// api-plumbing-drop: the [`FindBarOverlay`] contract is framework plumbing
/// (the per-window runtime drives it; `openapp-widgets` implements it), so the
/// `Widget` hook carries this opaque handle instead of `&dyn FindBarOverlay`.
/// `openapp-widgets` mints it through `crate::__private`; nothing an app can
/// name reads it.
pub struct FindBarOverlayRef<'a>(pub(crate) &'a (dyn FindBarOverlay + 'static));

/// The `&mut` counterpart of [`FindBarOverlayRef`]
/// ([`crate::WidgetInternals::as_find_bar_overlay_mut`]).
pub struct FindBarOverlayMut<'a>(pub(crate) &'a mut (dyn FindBarOverlay + 'static));

/// The presenter contract the runtime drives; defined in the crate's
/// `__private` plumbing seam (workspace-only, outside semver).
pub use crate::__private::FindBarOverlay;

#[cfg(test)]
mod preparation_frame_controls {
    use super::*;
    use crate::{GeometryCtx, WidgetBounds};
    use openapp_geo::{
        space::{Committed, Rect as SpaceRect},
        Affine,
    };
    use std::{cell::RefCell, rc::Rc};
    struct Capture(Rc<RefCell<Vec<SpaceRect<Committed>>>>);
    impl FindBarOverlay for Capture {
        fn find_next(&mut self, _: &WidgetArena) {}
        fn find_previous(&mut self, _: &WidgetArena) {}
        fn toggle_replace_mode(&mut self) {}
        fn dismiss(&mut self, _: &WidgetArena) {}
        fn set_search_query(&mut self, _: &WidgetArena, _: &str) {}
        fn current_search_query(&self) -> String {
            String::new()
        }
        fn match_counter_label(&self) -> String {
            String::new()
        }
        fn replace_all(&mut self, _: &WidgetArena, _: &str, _: &str) -> usize {
            0
        }
        fn current_match_index_for_test(&self) -> Option<usize> {
            None
        }
        fn match_count_for_test(&self) -> usize {
            0
        }

        fn hit_test_click(&mut self, _: openapp_geo::LayoutDirection, _: Rect, _: Point) -> bool {
            false
        }
        fn wants_dismiss(&mut self) -> bool {
            false
        }
        fn apply_pending_action(&mut self, _: &WidgetArena) -> bool {
            false
        }
    }
    impl Renderable for Capture {
        fn paint(&self, _: &mut PaintCtx<'_>, _: Rect) {}
    }
    impl Widget for Capture {
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn prepare_geometry(
            &self,
            ctx: &crate::GeometryCtx<'_>,
            bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            let viewport = match ctx.committed_bounds.as_ref() {
                Some(frame) => match frame.window_rect_to_committed(ctx.viewport) {
                    Some(viewport) => viewport,
                    None => return,
                },
                None => bounds, // explicit detached allocation, no mounted frame
            };
            self.0.borrow_mut().push(viewport);
        }
    }
    struct Parent {
        child: openapp_geo::WidgetId,
    }
    impl Renderable for Parent {
        fn paint(&self, _: &mut PaintCtx<'_>, _: Rect) {}
    }
    impl Widget for Parent {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn children(&self, children: &mut Vec<openapp_geo::WidgetId>) {
            children.push(self.child);
        }
        fn mapping(&self) -> crate::Mapping {
            crate::Mapping::new()
                .transform(Affine::scale(2.0, 2.0))
                .child_scroll(crate::MappingValue::from(Some(
                    openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 30.0),
                )))
        }
    }
    #[test]
    fn find_bar_preparation_uses_receiving_viewport_under_offset_scroll_and_transform() {
        crate::runtime::tests_support::on_main(|| {
            let seen = Rc::new(RefCell::new(Vec::new()));
            let mut arena = WidgetArena::new();
            arena.set_owning_window_raw(73);
            let (host, _) = arena.insert(Box::new(Capture(seen.clone())));
            let (parent, _) = arena.insert(Box::new(Parent { child: host }));
            arena.record_parent_link(host, parent);
            arena.set_window_root(Some(parent));
            let mut bounds = WidgetBounds::new();
            let host_box = Rect::new(120.0, 160.0, 200.0, 40.0);
            bounds.insert(host, host_box);
            bounds.insert(parent, Rect::new(100.0, 100.0, 500.0, 500.0));
            let app = openapp_style::Theme::light();
            let style = openapp_style::ComputedStyle::from_theme(&app);
            let viewport = openapp_geo::Rect::new(110.0, 120.0, 400.0, 300.0);
            arena.mappings.publish(&arena, &bounds);
            let ctx = GeometryCtx {
                detached_allocation: None,
                inherited_frame: None,
                committed_bounds: Some(
                    crate::Frame::for_geometry(&arena, &bounds, host)
                        .expect("mounted FindBar host"),
                ),
                viewport,
                theme: &style,
                app_theme: &app,
                arena: &arena,
                widget_id: host,
                scale_factor: 1.0,
                direction: openapp_geo::LayoutDirection::Ltr,
            };
            arena.get(host).unwrap().prepare_geometry(&ctx, host_box);
            assert_eq!(&*seen.borrow(), &[Rect::new(105.0, 140.0, 200.0, 150.0)],
                "actual native viewport must be projected into this host; root store bounds are not the receiving viewport");
            seen.borrow_mut().clear();
            let detached = GeometryCtx {
                detached_allocation: None,
                inherited_frame: None,
                committed_bounds: None,
                ..ctx
            };
            arena
                .get(host)
                .unwrap()
                .prepare_geometry(&detached, host_box);
            assert_eq!(
                &*seen.borrow(),
                &[host_box],
                "explicit detached branch uses its supplied allocation"
            );
        });
    }
    #[test]
    fn preparation_context_owns_a_frame_not_a_bounds_store() {
        let source = include_str!("geometry.rs");
        assert!(source.contains("pub committed_bounds: Option<crate::Frame<'a>>"));
        let visible = source
            .split("pub fn visible_rect(")
            .nth(1)
            .unwrap()
            .split("pub fn prepare_detached(")
            .next()
            .unwrap();
        assert!(visible.contains("frame.content_of(self.viewport, rect)"));
        assert!(!visible.contains("recipient_mapping("));
    }
}

#[cfg(test)]
mod preparation_publication_source_control {
    #[test]
    fn frame_constructor_does_not_republish_mapping_per_recipient() {
        let source = include_str!("frame.rs");
        let ctor = source
            .split("pub(crate) fn for_geometry(")
            .nth(1)
            .expect("Geometry Frame constructor required");
        let ctor = ctor
            .split("    // Clones of one with_frame")
            .next()
            .unwrap();
        assert!(
            !ctor.contains(".publish("),
            "volatile Mapping must publish at the pass boundary, not per recipient"
        );
        let runtime = include_str!("runtime.rs");
        assert!(runtime.contains("arena.mappings.publish(&arena, &self.bounds);"));
    }
}

#[cfg(test)]
mod factory_fixture {
    use super::*;
    #[derive(Default)]
    pub(crate) struct TestFindBarController {
        /// Whether replace mode is currently visible. Toggleable for
        /// shape-parity with the real bar; has no functional effect.
        replace_mode: bool,
        /// Query buffer for shape-parity with the real bar.
        /// `set_search_query` stores into this field; `current_search_query`
        /// reads back. The no-target degenerate path still tracks typed
        /// characters so the dispatcher's TextInput intercept arm exercises
        /// the same code shape (set→read→append loop) regardless of which
        /// registry minted the bar.
        query: String,
    }

    impl FindBarOverlay for TestFindBarController {
        fn find_next(&mut self, _arena: &crate::arena::WidgetArena) {}
        fn find_previous(&mut self, _arena: &crate::arena::WidgetArena) {}
        fn toggle_replace_mode(&mut self) {
            self.replace_mode = !self.replace_mode;
        }
        // G111: `TestFindBarController` tracks replace mode in its own field but exposes no
        // `overlay_replace_field_rect`, so the trait default (which infers mode
        // from that rect) would always report `false`. Override to return the
        // tracked flag so the drain's idempotence logic is correct for the noop
        // registry too.
        fn is_replace_mode(&self) -> bool {
            self.replace_mode
        }
        fn dismiss(&mut self, _arena: &crate::arena::WidgetArena) {}

        fn set_search_query(&mut self, _arena: &crate::arena::WidgetArena, query: &str) {
            self.query = query.to_string();
        }

        fn current_search_query(&self) -> String {
            self.query.clone()
        }

        fn match_counter_label(&self) -> String {
            "No matches".to_string()
        }

        fn replace_all(
            &mut self,
            _arena: &crate::arena::WidgetArena,
            _find: &str,
            _with: &str,
        ) -> usize {
            0
        }

        fn current_match_index_for_test(&self) -> Option<usize> {
            None
        }

        fn match_count_for_test(&self) -> usize {
            0
        }

        /// No-op hit-test — the no-target FindBar
        /// has no anchored bounds and consumes no clicks.
        fn hit_test_click(
            &mut self,
            _direction: openapp_geo::LayoutDirection,
            _viewport: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _pos: openapp_geo::space::Point<openapp_geo::space::Committed>,
        ) -> bool {
            false
        }

        fn wants_dismiss(&mut self) -> bool {
            false
        }

        fn apply_pending_action(&mut self, _arena: &crate::arena::WidgetArena) -> bool {
            // No-target bar never records a button action.
            false
        }
    }

    // The core-only fallback obeys the same actual-widget factory contract.
    impl crate::Renderable for TestFindBarController {
        fn paint(
            &self,
            _: &mut crate::PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl crate::Widget for TestFindBarController {
        fn mount(&self, _mount: &crate::MountCtx<'_>) {
            crate::widget_internals::register_widget_probes::<Self>();
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::StructuralContainer {
                own_size: crate::OwnSize::Auto,
                children: Vec::new(),
            })
        }
        fn geometry(&self) -> Option<crate::GeometryMount> {
            Some(crate::GeometryMount::prepare())
        }
    }

    impl crate::widget_internals::WidgetProbes for TestFindBarController {
        fn as_find_bar_overlay(&self) -> Option<FindBarOverlayRef<'_>> {
            Some(FindBarOverlayRef(self))
        }
        fn as_find_bar_overlay_mut(&mut self) -> Option<FindBarOverlayMut<'_>> {
            Some(FindBarOverlayMut(self))
        }
    }
}
#[cfg(test)]
pub(crate) use factory_fixture::TestFindBarController;
