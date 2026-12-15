//! findable-v2 Card C2 — `Widget::as_findable` first-class hook witness.
//!
//! Pins the load-bearing seam this card lands: an ARBITRARY widget that
//! implements [`openapp_widget::Findable`] and overrides
//! [`openapp_widget::Widget::as_findable`] is reachable as a
//! `&dyn Findable` DIRECTLY off the arena's `&dyn Widget`
//! (`arena.get(id).as_findable()`), with NO `FindableRegistry`
//! registration and NO per-widget bridge closure. This is the whole
//! point of moving `Findable` down into `openapp-widget`: the Widget
//! trait can now name it, so the object-safe `as_findable` hook replaces
//! the erased `register_findable` + downcast-bridge dance for
//! resolution.
//!
//! # RED at HEAD (right reason)
//!
//! At HEAD neither `openapp_widget::Findable` nor `Widget::as_findable`
//! exists (Findable lives in `openapp-text`; the Widget trait has no
//! `as_findable`), so this file cannot compile — the new-surface RED
//! idiom (AP#15): the hook + the down-moved type ARE the deliverable, so
//! an assertion-level RED is impossible until the surface exists. Once
//! Card C2 lands, every assertion below passes.
//!
//! # AP#18 revert-replay target
//!
//! The load-bearing production element is the `as_findable` OVERRIDE
//! returning `Some(self)` PLUS the trait method's presence. Neuter the
//! override (`as_findable` → `None`) and
//! `arena.get(id).unwrap().as_findable().is_some()` flips RED; the
//! default (non-overriding) widget's `as_findable()` must stay `None`.

use openapp_geo::Size;
use openapp_widget::{FindMatch, FindOptions, Findable, PaintCtx, Renderable, Widget, WidgetArena};

/// A minimal custom widget carrying a fixed content string. It is
/// `Findable` (substring search) and overrides `as_findable` to expose
/// itself — the arbitrary-third-party-widget shape the hook must serve.
struct FindableProbe {
    content: String,
}

impl Findable for FindableProbe {
    fn find(&self, query: &str, _opts: FindOptions) -> Vec<FindMatch> {
        if query.is_empty() {
            return Vec::new();
        }
        self.content
            .match_indices(query)
            .map(|(start, _)| FindMatch::bytes(start..start + query.len()))
            .collect()
    }
}

impl Renderable for FindableProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FindableProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn as_findable(&self) -> Option<&dyn Findable> {
        Some(self)
    }
}

/// A widget that is NOT `Findable` at all — proves the trait default is
/// `None` (the correct shape for Button / Container / Spacer / ...).
struct PlainWidget;

impl Renderable for PlainWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PlainWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // as_findable: default None (leaf, non-Findable).
}

/// The headline reachability seam: insert a `Findable` custom widget,
/// resolve `&dyn Findable` DIRECTLY off `arena.get(id)` via
/// `as_findable`, and run `find()` — all WITHOUT any registry
/// registration or bridge closure.
#[test]
fn custom_findable_widget_reachable_via_as_findable_without_registry() {
    let mut arena = WidgetArena::new();
    let (id, _h) = arena.insert_dyn(Box::new(FindableProbe {
        content: "foo bar foo".to_string(),
    }));

    let w: &dyn Widget = arena.get(id).expect("inserted probe is reachable");
    let findable = w
        .as_findable()
        .expect("a widget overriding as_findable resolves &dyn Findable off &dyn Widget");

    let matches = findable.find("foo", FindOptions::default());
    assert_eq!(
        matches.len(),
        2,
        "as_findable-resolved find() must return the widget's own matches \
         (two 'foo' in 'foo bar foo') with no registry registration"
    );
    assert_eq!(matches[0], FindMatch::bytes(0..3));
    assert_eq!(matches[1], FindMatch::bytes(8..11));
}

/// The trait default: a non-Findable widget resolves `None` — so the
/// runtime's `as_findable()`-driven resolution correctly rejects
/// non-searchable widgets.
#[test]
fn non_findable_widget_as_findable_is_none() {
    let mut arena = WidgetArena::new();
    let (id, _h) = arena.insert_dyn(Box::new(PlainWidget));
    let w: &dyn Widget = arena.get(id).expect("inserted plain widget is reachable");
    assert!(
        w.as_findable().is_none(),
        "a widget that does not override as_findable must resolve None"
    );
}
