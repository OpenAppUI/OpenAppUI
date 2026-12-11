//! **CLASS B — TEMPLATE vs MOUNTED (lifecycle sweep, runtime seam).**
//!
//! `Popup::content_as::<T>()` is the typed read-back of a Popup's content — the
//! successor to the removed `pub content: W` field. It reads `self.content`,
//! which the retained `register_children` drain MOVES into the arena at the
//! Popup's own `insert_dyn` (`popup.rs:969-988`: `content.take()` →
//! `content == None` post-drain). So `content_as` sees the content ONLY on the
//! UN-mounted template; once the Popup is mounted the content is a distinct
//! arena-resident object and `content_as` returns `None`.
//!
//! This is the seam that left G67's row-anchor accessors (`Menu::row_anchor_rect`
//! / `Menu::cursor_signal`) with no app caller: an app that opened a menu
//! the sanctioned way held only a mounted Popup, and `content_as::<Menu>()` on
//! it read the never-painted template (whose `row_anchor_rect` is `None` by
//! contract). G84/B7 answered it with `MenuButton::highlighted_row_anchor_signal`, NOT
//! by making `content_as` reach the mounted content — so the template-only
//! boundary is still live public surface, and this witness PINS it so the
//! contract cannot silently drift.
//!
//! Observable is the real arena-resident Popup (band-aid-immune): pre-mount
//! `content_as` is `Some`, post-drain it is `None`. RED means the contract
//! changed (either the template stopped exposing content pre-mount, or the
//! mounted Popup began exposing arena content through `content_as`). DO NOT
//! `#[ignore]`.

#![forbid(unsafe_code)]

use std::any::Any;
use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_widget::{PaintCtx, Popup, Renderable, Runtime, Widget};

/// A uniquely-typed leaf so `content_as::<Marker>()` is unambiguous.
struct Marker;
impl Renderable for Marker {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Marker {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Marker"
    }
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).expect("non-zero window id"))
}

/// CLASS B — instance `popup.rs:673-677` (`Popup::content_as`) over the
/// `popup.rs:969-988` drain.
///
/// RED (either half) means the template-vs-mounted boundary of `content_as`
/// moved: (a) the un-mounted template stopped exposing its content, or (b) the
/// MOUNTED Popup began exposing arena-resident content through `content_as` —
/// the latter is precisely the seam whose ABSENCE left G67's accessors with no
/// caller. The invariant, not derived geometry.
#[test]
fn popup_content_as_reads_only_the_unmounted_template() {
    // PRE-drain: the standalone template exposes its typed content.
    let template = Popup::new(Marker);
    assert!(
        template.content_as::<Marker>().is_some(),
        "class B baseline: an UN-mounted Popup template exposes its content \
         through content_as (the pre-drain path the removed `pub content: W` \
         served)"
    );

    // Mount: `insert_dyn` fires the Popup's own `register_children`, draining
    // `content` into the arena as a distinct object.
    let mut runtime = Runtime::new(wid(0xB0_0008));
    let (id, _handle) = runtime.arena_mut().insert_dyn(Box::new(template));
    runtime.set_root(id);

    let arena = runtime.arena();
    let mounted = arena
        .get(id)
        .expect("the Popup is arena-resident after insert_dyn");
    let mounted_popup = (mounted as &dyn Any)
        .downcast_ref::<Popup>()
        .expect("root widget is a Popup");

    assert!(
        mounted_popup.content_as::<Marker>().is_none(),
        "class B: a MOUNTED Popup's content_as reads the UN-mounted template \
         only — the real content now lives in the arena as a separate object \
         and is unreachable through content_as. RED here means the template \
         boundary drifted; this is the seam gap that left G67's \
         Menu::row_anchor_rect with no app-facing caller (answered instead by \
         MenuButton::highlighted_row_anchor_signal, G84/B7)."
    );
}
