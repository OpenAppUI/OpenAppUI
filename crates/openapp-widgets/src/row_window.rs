//! Reactive virtual-row window policy shared by list and table model adapters.
use crate::scroll::ScrollController;
use openapp_signals::ReadSignal;
use std::{cell::Cell, ops::Range, rc::Rc};

pub(crate) fn gate(
    count: impl Fn() -> usize + 'static,
    scroll: &ScrollController,
    pitch: &Rc<Cell<f32>>,
) -> ReadSignal<Range<usize>> {
    let (scroll, pitch) = (scroll.clone(), pitch.clone());
    openapp_signals::derived(move || {
        let (offset, viewport) = (scroll.offset_signal(), scroll.viewport_size_signal());
        band(count(), pitch.get(), offset.get().y, viewport.get().height)
    })
}
/// The rows to mount of `count` rows `pitch` tall, scrolled by `offset` in a
/// body `height` tall.
pub(crate) fn band(count: usize, pitch: f32, offset: f32, height: f32) -> Range<usize> {
    let visible = openapp_layout::rows::FixedRows::new(pitch).visible(count, offset, height);
    openapp_widget::ItemRows::<usize>::band(visible, count)
}
pub(crate) fn content_revision<M: openapp_model::ModelChannels + ?Sized>(model: &M) -> u64 {
    let reactivity = model.reactivity();
    reactivity.track_content();
    reactivity.revision()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn equal_windows_suppress_publication_but_count_and_pitch_recompute() {
        crate::test_worker::on_main(|| {
            let count = openapp_signals::Signal::new(100usize);
            let read = count.clone();
            let scroll = ScrollController::new();
            scroll.set_content_size_for_test(openapp_geo::Size {
                width: 100.0,
                height: 2000.0,
            });
            scroll.set_viewport_size_for_test(openapp_geo::Size {
                width: 100.0,
                height: 99.0,
            });
            let pitch = Rc::new(Cell::new(20.0));
            let band = gate(move || read.get(), &scroll, &pitch);
            let read = band.clone();
            let runs = Rc::new(Cell::new(0));
            let seen = runs.clone();
            let _effect = openapp_signals::guarded_effect(move || {
                let _ = read.get();
                seen.set(seen.get() + 1);
            });
            openapp_signals::SignalRuntime::flush();
            let initial = band.peek();
            let baseline = runs.get();
            scroll
                .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 1.0));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(band.peek(), initial);
            assert_eq!(runs.get(), baseline);
            scroll.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 400.0),
            );
            openapp_signals::SignalRuntime::flush();
            assert!(band.peek().start > initial.start);
            count.set(3);
            openapp_signals::SignalRuntime::flush();
            assert!(band.peek().end <= 3);
            pitch.set(40.0);
            // Pitch is committed before the viewport's normal signal publication.
            scroll.set_viewport_size_for_test(openapp_geo::Size {
                width: 100.0,
                height: 120.0,
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                band.peek(),
                openapp_widget::ItemRows::<usize>::band(
                    openapp_layout::rows::FixedRows::new(40.0).visible(
                        3,
                        scroll.offset_signal().peek().y,
                        120.0
                    ),
                    3
                )
            );
        });
    }
}
