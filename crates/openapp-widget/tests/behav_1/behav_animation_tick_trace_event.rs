//! §15.3 (audit finding 15B-4) — `animation::tick` trace event behavioral
//! witness (AP#18 revert-replay).
//!
//! An `Animated<T>` is a widget-agnostic *signal* integrator — it owns a
//! `Signal<T>`, not a widget. So the honest identity of an animation tick
//! is THE SIGNAL IT DRIVES. This witness pins that
//! `Runtime::advance_animations` emits one `animation::tick` Event per
//! animation that WROTE its signal this frame, carrying:
//!   - `window_id` (u64) == the runtime's raw `WindowId`,
//!   - `anim_id`   (u64)  — the per-runtime registry key,
//!   - `signal`    (u64) == the animated signal's `.id().as_u64()` — the
//!                          SAME key `signal::set` carries (cross-event JOIN),
//!   - `t`         (f64)  — the EASED interpolation fraction applied this
//!                          frame (honest geometry, NOT a completion flag),
//!   - `settled`   (bool) == true on EXACTLY the final writing tick.
//!
//! It also asserts the emitted `signal` equals the key on the paired
//! `signal::set` events — proving the two streams are directly joinable
//! (DevTools resolves the real subscribing widgets via
//! `SignalRuntime::widget_subscriptions()` off this key).
//!
//! # AP#18 revert-replay
//!
//! RED before Changes 1-3 (no `animation::tick` emit exists → zero such
//! Events → the `>= 1` assertion fails at the count comparison). GREEN
//! after. Reverting the `openapp_trace::event!("animation::tick", …)` block
//! in `Runtime::advance_animations` returns this to RED.
//!
//! All work runs pinned to a singleton main-thread worker so the
//! `openapp_signals::SignalRuntime` + trace-subscriber thread assertions
//! pass (the subscriber install/emit/read/drop all land on one thread).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_platform::WindowId;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use openapp_widget::animation::{animated, set_reduce_motion_for_test, Easing};
use openapp_widget::Runtime;

/// Raw `WindowId` for the runtime under test. Round-trips to the emitted
/// `window_id` field via `WindowId::raw().get()`.
const WIN_RAW: u64 = 0xA17E; // "AliTE" — a distinctive non-1 id.

// ---------------------------------------------------------------------------
// Singleton-worker thread pin (mirrors seam_animated_value_lifecycle.rs).
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

// ---------------------------------------------------------------------------
// Field extractors.
// ---------------------------------------------------------------------------

fn field_u64(rec: &TraceRecord, key: &str) -> Option<u64> {
    rec.fields.iter().find_map(|(k, v)| match v {
        OwnedFieldValue::U64(n) if k == key => Some(*n),
        _ => None,
    })
}

fn field_f64(rec: &TraceRecord, key: &str) -> Option<f64> {
    rec.fields.iter().find_map(|(k, v)| match v {
        OwnedFieldValue::F64(n) if k == key => Some(*n),
        _ => None,
    })
}

fn field_bool(rec: &TraceRecord, key: &str) -> Option<bool> {
    rec.fields.iter().find_map(|(k, v)| match v {
        OwnedFieldValue::Bool(b) if k == key => Some(*b),
        _ => None,
    })
}

// ---------------------------------------------------------------------------
// The witness.
// ---------------------------------------------------------------------------

/// A duration-easing (`Linear`, 100ms) animation driven to completion in
/// 30ms steps emits one `animation::tick` per WRITING tick, all carrying
/// the driven-signal key, honest eased `t`, and `settled=true` on exactly
/// the final writing tick — joinable to the paired `signal::set` events.
#[test]
fn animation_tick_emits_signal_keyed_events_with_settled_on_final_write() {
    on_main(|| {
        set_reduce_motion_for_test(false);

        // Subscriber installed BEFORE any animation work so we capture
        // every tick's emit. RAII guard drops (restoring the prior slot)
        // at the end of this on_main job — same thread it installed on.
        let trace = TestSubscriber::install();

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(WIN_RAW).unwrap()));
        let a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(100), Easing::Linear);
            a.animate_to(10.0);
            a
        });
        // The join key: the SAME u64 the trace stream carries in both
        // `animation::tick`'s `signal` and `signal::set`'s `signal`.
        let signal_key = a.value_signal().id().as_u64();

        // Drive to completion: 30+30+30+30 = 120ms over a 100ms Linear
        // animation. Writing ticks land at t≈0.3, 0.6, 0.9, then the clamp
        // to 1.0 (settled). The 5th tick writes nothing (elapsed already
        // == duration → the impl's `return DEAD` no-emit path).
        for _ in 0..5 {
            runtime.advance_animations(Duration::from_millis(30));
        }

        let records = trace.subscriber().records();

        // ---- Our animation's `animation::tick` events -----------------
        let ticks: Vec<&TraceRecord> = records
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "animation::tick")
            .filter(|r| field_u64(r, "window_id") == Some(WIN_RAW))
            .filter(|r| field_u64(r, "signal") == Some(signal_key))
            .collect();

        assert!(
            ticks.len() >= 2,
            "[15B-4] expected >= 2 animation::tick Events (window_id={WIN_RAW}, \
             signal={signal_key}) — at least one mid-flight (settled=false) and \
             the final settled=true tick. At HEAD (no emit) this is 0. Got {}: \
             {ticks:#?}",
            ticks.len()
        );

        // Every tick carries a real registry key.
        for (i, r) in ticks.iter().enumerate() {
            assert!(
                field_u64(r, "anim_id").is_some(),
                "[15B-4] animation::tick #{i} must carry a u64 `anim_id`; got {r:#?}"
            );
        }

        // `t` is honest EASED geometry in [0,1] for a duration easing —
        // finite, and NOT pinned to a constant. A band-aid that emits
        // `t=1.0` always fails the first-tick check.
        let ts: Vec<f64> = ticks
            .iter()
            .map(|r| {
                field_f64(r, "t")
                    .unwrap_or_else(|| panic!("[15B-4] animation::tick missing f64 `t`: {r:#?}"))
            })
            .collect();
        for (i, &t) in ts.iter().enumerate() {
            assert!(
                t.is_finite() && (-1e-6..=1.0 + 1e-3).contains(&t),
                "[15B-4] Linear tick #{i} `t` must be finite in [0,1]; got {t}"
            );
        }
        assert!(
            ts[0] < 0.5,
            "[15B-4] the FIRST writing tick (t≈0.3) must carry real eased \
             geometry well below 1.0 — proving `t` is the applied fraction, \
             not a completion stand-in; got {}",
            ts[0]
        );

        // `settled` is true on EXACTLY the final writing tick.
        let settled: Vec<bool> = ticks
            .iter()
            .map(|r| {
                field_bool(r, "settled").unwrap_or_else(|| {
                    panic!("[15B-4] animation::tick missing bool `settled`: {r:#?}")
                })
            })
            .collect();
        let settled_count = settled.iter().filter(|&&s| s).count();
        assert_eq!(
            settled_count, 1,
            "[15B-4] exactly ONE animation::tick must carry settled=true (the \
             tick that reached rest); got {settled_count} across {settled:?}"
        );
        assert!(
            *settled.last().expect("ticks non-empty"),
            "[15B-4] the LAST writing tick must be the settled one; got {settled:?}"
        );
        assert!(
            settled[..settled.len() - 1].iter().all(|&s| !s),
            "[15B-4] every tick BEFORE the final one must be settled=false; got {settled:?}"
        );
        // The settled tick lands Linear at exactly t=1.0.
        let settled_t = *ts.last().expect("ticks non-empty");
        assert!(
            (settled_t - 1.0).abs() < 1e-3,
            "[15B-4] the settled (final) Linear tick lands at t=1.0; got {settled_t}"
        );

        // ---- The cross-event JOIN holds ------------------------------
        // Every writing tick's `signal::set` carries the SAME `signal`
        // key, so a DevTools timeline can join the two streams on it.
        let sets: Vec<&TraceRecord> = records
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "signal::set")
            .filter(|r| field_u64(r, "signal") == Some(signal_key))
            .collect();
        assert!(
            !sets.is_empty(),
            "[15B-4] the animation's writes must appear as `signal::set` Events \
             carrying the SAME `signal` key {signal_key} as `animation::tick` — \
             the join is the whole point"
        );
        assert_eq!(
            sets.len(),
            ticks.len(),
            "[15B-4] each WRITING tick emits exactly one `signal::set` (the write) \
             and one `animation::tick` (the emit) with the same key — counts must \
             match; sets={} ticks={}",
            sets.len(),
            ticks.len()
        );
    });
}
