//! P3.3 T4 — Disabled bit reflects the declared signal value.
//!
//! **Producer (card w3-05):** the RUNTIME, not the widget body. Each node
//! declares its disabled input through [`openapp_widget::Widget::disabled_source`];
//! `Runtime::layout` reads it (tracked) and writes `pseudo::DISABLED` before
//! the tab ring is rebuilt and before paint. Pre-w3-05 the widget's `paint`
//! polled its own signal into the bit (`WidgetArena::poll_disabled`, deleted),
//! so the bit did not exist until the first paint.
//!
//! **Observable:** the arena's `pseudo_state_bits` after a `layout` pass —
//! set by a `true` input, cleared by a `false` one, and no other bit touched
//! (a root has no ancestor, so `DISABLED_INHERITED` stays clear too).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{MaybeSignal, Signal, SignalScope};
use openapp_widget::{pseudo, PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

struct PlainWidget {
    disabled: MaybeSignal<bool>,
}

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
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        Some(self.disabled.clone())
    }
}

const VIEW: Size = Size {
    width: 200.0,
    height: 200.0,
};

#[test]
fn seam_pseudo_state_disabled_bit_reflects_polled_signal_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let disabled = Signal::new(false);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(35).unwrap()));
            let (id, _h) = runtime.arena_mut().insert(Box::new(PlainWidget {
                disabled: disabled.clone().into(),
            }));
            runtime.set_root(id);
            let bit = |rt: &Runtime| rt.arena().pseudo_state_bits(id) & pseudo::DISABLED != 0;

            runtime.layout(VIEW);
            assert!(
                !bit(&runtime),
                "P3.3 T4 pre: an enabled input leaves DISABLED clear"
            );

            // The input flips to `true`: the next layout pass SETS the bit —
            // before any paint.
            disabled.set(true);
            runtime.layout(VIEW);
            assert!(
                bit(&runtime),
                "P3.3 T4 — a `true` input MUST set DISABLED on the next layout pass"
            );

            // A repeat pass with the same input keeps it set.
            runtime.layout(VIEW);
            assert!(bit(&runtime), "P3.3 T4 — the bit is stable across passes");

            // Re-enabled: the next pass CLEARS it.
            disabled.set(false);
            runtime.layout(VIEW);
            assert!(
                !bit(&runtime),
                "P3.3 T4 — a `false` input MUST clear DISABLED on the next pass"
            );

            // No other bit is touched (a root has no ancestor either).
            disabled.set(true);
            runtime.layout(VIEW);
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & !pseudo::DISABLED,
                0,
                "P3.3 T4 — producing DISABLED MUST NOT touch any other bit"
            );
        });
    });
}
