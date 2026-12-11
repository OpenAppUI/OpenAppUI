//! The signal-keyed combinators take any readable signal. A `derived` output
//! and a `*_signal()` getter are read-only handles; the combinators only read
//! their key, so they accept them as well as an owned `Signal` (the companion
//! of the API-baseline arm in `conf_2::conf_footgun_surface`).

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::Size;
use openapp_signals::{derived, Signal, SignalScope};
use openapp_test_worker::on_main;
use openapp_widget::{
    crossfade_from, debounce, dynamic, loadable, suspend, Loadable, PaintCtx, Renderable,
    SuspenseState, Widget,
};

struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn every_signal_keyed_combinator_accepts_a_derived_key() {
    on_main(|| {
        SignalScope::new().run(|| {
            let source = Signal::new(3u32);
            let s = source.clone();
            let doubled = derived(move || s.get() * 2);
            let _a = dynamic(doubled.clone(), (), |_: &u32, _| Leaf);
            let _b = dynamic(doubled.clone(), (), |_: &u32, _: &()| Leaf);
            let _c = crossfade_from(doubled.clone(), |_: &u32| Leaf);
            let state = Signal::new(SuspenseState::<u32>::Loading);
            let _d = suspend(state.read_only(), || Leaf, |_: &u32| Leaf);
            let data = Signal::new(Loadable::<u32, String>::Idle);
            let _e = loadable(
                data.read_only(),
                || Leaf,
                || Leaf,
                |_: &u32| Leaf,
                |_: &u32| Leaf,
                |_: &String| Leaf,
            );
            let out = debounce(doubled, Duration::from_millis(10));
            assert_eq!(
                out.peek(),
                6,
                "the debounced output is seeded from the derived key"
            );
            // An owned Signal still converts.
            let _f = dynamic(source, (), |_: &u32, _| Leaf);
        });
    });
}
