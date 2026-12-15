//! **Phase 6.3 airtight — certify follow-up: DateTimePicker no-paint-between
//! anti-clobber.**
//!
//! The sibling `behav_p63_datetime_picker_sync.rs::half_edit_after_external_write
//! _does_not_clobber_other_half` inserts a `repaint()` (the paint()-reconcile)
//! between the external write and the half edit, so it only proves the WITH-paint
//! ordering. Redraws are async (about_to_wait/request_redraw), so a programmatic
//! `selected.set(..)` and a user half-edit can share one event burst with NO
//! paint serviced between them. This witness drives that exact ordering through
//! the REAL dispatch path (a time-half `Scroll`) with NO repaint, and asserts
//! the externally-set DATE survives.
//!
//! **RECONCILED at phase7.3 `p7-3-13` (the arena-sole-owner migration).** The
//! halves of a MOUNTED composite are ARENA CHILDREN now: the runtime's arena
//! hit-test dispatches the Scroll to `TimePicker::handle` DIRECTLY under its
//! own committed rect (the G12 recipient-committed-bounds contract) — the
//! composite's cached-rect `handle()` forwarding this witness previously drove
//! is the PRE-drain (value-box) path only and never runs for a mounted
//! composite. The witness therefore drives `runtime.dispatch_event` (the real
//! production entry, the `behav_p63_datetime_picker_combines_halves` idiom)
//! instead of calling the composite's `handle()` by hand. The anti-clobber
//! property is now carried by the TIME half's `on_change` recompose bridge,
//! which reads the OTHER half from the COMBINED source of truth
//! (`selected.peek().date`) at fire time — so an external date write in the
//! same event burst survives with NO paint between. Same seed, same external
//! write, same assertions — only the dispatch idiom moved to the migrated
//! production path.
//!
//! AP#18: neutering the time half's `on_change` recompose bridge in
//! `DateTimePicker::new` (or its `selected.peek().date` other-half read) means
//! the arena-routed time tick either never reaches the combined signal (the
//! time-changed sanity assert re-REDs) or recomposes from a stale projection
//! and clobbers the externally-set date (the preservation assert re-REDs).
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventResult, Runtime};
use openapp_widgets::{CalendarDate, DateTime, DateTimePicker, Time};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: f32 = 420.0;
const SURFACE_H: f32 = 32.0;

fn mount(sig: Signal<DateTime>) -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(63099).unwrap()));
    let dtp = runtime.scope_run(|| DateTimePicker::new(sig));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(dtp));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    let mut mock = openapp_paint::test_support::mock::MockPainter::new();
    runtime.paint(&mut mock);
    (runtime, id)
}

fn dtp_ref(runtime: &Runtime, id: WidgetId) -> std::cell::Ref<'_, DateTimePicker> {
    // p7-3-01b: project the shared arena guard onto the concrete widget.
    std::cell::Ref::map(runtime.arena(), |a| {
        (a.get(id).expect("root present") as &dyn std::any::Any)
            .downcast_ref::<DateTimePicker>()
            .expect("root is a DateTimePicker")
    })
}

fn time_half_rect(
    runtime: &Runtime,
    id: WidgetId,
) -> openapp_geo::space::Rect<openapp_geo::space::Visual> {
    dtp_ref(runtime, id).time_half_rect_for_test()
}

#[test]
fn time_edit_after_external_write_with_no_paint_preserves_external_date() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let date0 = CalendarDate::from_ymd(2026, 4, 15);
            let time0 = Time::from_hms(9, 30, 0);
            let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));
            let (mut runtime, id) = mount(sig.clone());

            // External write moves the DATE far from the seed. NO repaint follows
            // (the production async-redraw race): date_signal is now stale.
            let ext_date = CalendarDate::from_ymd(2030, 12, 25);
            sig.set(DateTime::new(ext_date, time0));

            // Drive a real time-half Scroll through the runtime dispatch path
            // (arena hit-test → the arena-resident TimePicker — phase7.3
            // p7-3-13). Walk a few x offsets across the time half to land on a
            // time segment (the exact sub-segment layout is internal); ANY hit
            // that changes the time exercises the recompose path.
            let tr = time_half_rect(&runtime, id);
            let cy = tr.origin.y + tr.size.height * 0.5;
            let mut changed = false;
            for frac in [0.15_f32, 0.35, 0.55, 0.75] {
                let pos = openapp_geo::space::Point::new(tr.origin.x + tr.size.width * frac, cy);
                if {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = pos;
                    let __w606_input_2 = 1.0;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;
                    let dy: f32 = __w606_input_2;
                    runtime.dispatch_event(&UiEvent::Scroll {
                        phase: openapp_platform::ScrollPhase::Moved,
                        pos,
                        delta_x: 0.0,
                        delta_y: dy,
                        modifiers: Default::default(),
                    })
                } == EventResult::Handled
                {
                    changed = true;
                    break;
                }
            }
            assert!(
                changed,
                "a time-half Scroll must hit a segment + be Handled (time half rect {tr:?})"
            );

            // Owner ruling #1: the time half's recompose bridge is an EFFECT on
            // the projected time Signal — it runs at the flush (still with NO
            // paint between, the anti-clobber property under test).
            openapp_signals::SignalRuntime::flush();
            let after = sig.peek();
            // THE BUG (pre-fix): the time recompose read the stale seed date and
            // clobbered the externally-set 2030-12-25 back to 2026-04-15.
            assert_eq!(
                after.date, ext_date,
                "no-paint-between: a time edit after an external date write MUST preserve the \
                 external date (got {:?}, want {ext_date:?}). Post-p7-3-13 this is carried by \
                 the time half's on_change bridge reading `selected.peek().date` at fire time; \
                 neutering that other-half read makes recompose clobber it (AP#18).",
                after.date
            );
            assert_ne!(
                after.time, time0,
                "sanity: the time-half scroll actually changed the time"
            );
        });
    });
}
