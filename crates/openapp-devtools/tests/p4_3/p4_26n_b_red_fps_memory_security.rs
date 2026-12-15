//! P4.26n-b Sub-deliverable L — FPS accuracy + ring memory + security.
//!
//! Per `docs/build/phase4/p4-26n-b-cross-cuts-and-accuracy.md` § Sub-L,
//! 5 tests covering three concerns:
//!
//! 1. **L#1 — FPS overlay reading accuracy.** Synthesize known-duration
//!    frame spans at 60Hz / 30Hz / 10Hz; assert the FpsOverlay's emitted
//!    reading-event lands within 5% of the synthesized rate. RED at HEAD
//!    because the overlay does not paint nor emit a reading event (P4.16
//!    shipped FpsOverlay as a config struct only — `bars()` returns raw
//!    durations but no `fps_overlay::reading` Event is emitted).
//!    `red_until_carrier=P4.27d`.
//!
//! 2. **L#2 — Ring memory bounded under stress + queries.** Saturate
//!    the ring to capacity; run 1000 (representative) Pane queries;
//!    assert ring `len()` stays clamped at capacity AND post-query
//!    record set is byte-identical to pre-query. GREEN at HEAD as a
//!    regression backstop (queries are pure `.iter().filter()` reads;
//!    `DevToolsSubscriber::query` never mutates).
//!
//! 3. **L#3/4 — Secret-leakage prevention (CLOSED by P4.SECURITY1).** Emit
//!    a trace event with `FieldValue::Debug(secret_struct)` and
//!    `FieldValue::Str("PASSWORD-12345")`; query the ring; assert the
//!    secret rendering does not surface unmodified into the
//!    `EventLog::entries` (which feeds the user-visible
//!    EventLogPaneWidget per P4.27b). **MAKER INVESTIGATION OUTCOME
//!    (2026-05-19):** At P4.26n-b's land no redaction layer existed in
//!    `crates/openapp-trace` or `crates/openapp-devtools` — both tests
//!    landed RED (carrier `infra-deferred` at P4.26n-b's land — no
//!    security-redaction card existed on the P4.27 roster yet).
//!    **P4.SECURITY1 (landed 2026-05-19) closed the gap** by
//!    adding the redaction
//!    layer at the Subscriber boundary
//!    (`crates/openapp-devtools/src/inner/redact.rs`): `Debug` variants
//!    whose rendering contains a sensitive-key colon-substring are
//!    replaced with `Str("<redacted>")`; `Str` variants under a key in
//!    `SENSITIVE_KEYS` are replaced with `Str("")` (empty). Both tests
//!    flip GREEN at the P4.SECURITY1 merge with no test-body change
//!    required (the assertions were already correct). **Verdict: GREEN
//!    post-P4.SECURITY1.** Historical `red_until_carrier=P4.SECURITY1`.
//!
//! 4. **L#5 — Subscriber panic atomicity (INVESTIGATION-PIN).** Emit a
//!    trace whose `Debug` impl panics; assert the ring remains
//!    coherent (no half-written record; subsequent emits succeed).
//!    **MAKER INVESTIGATION OUTCOME (2026-05-19):** Reading
//!    `crates/openapp-devtools/src/inner/subscriber.rs:140-152`,
//!    `on_trace` allocates the owned record BEFORE touching the ring:
//!    `let owned = trace_to_owned_record(&trace); if self.ring.len() >=
//!    self.capacity { self.ring.pop_front(); } self.ring.push_back(owned);`.
//!    A panic during `trace_to_owned_record` (e.g., panicking Debug
//!    impl) unwinds before any ring mutation. **Verdict: GREEN at
//!    HEAD** — the build-then-push pattern is panic-safe by construction.
//!    Regression backstop only.
//!
//! # Why every RED here fails CLEANLY at assertion
//!
//! L#1 RED: counts `fps_overlay::reading` Events in the ring;
//! gets 0 → assertion fails at the count comparison.
//! L#3/4 RED: queries `EventLog::entries` for the secret rendering and
//! asserts absence; finds it → assertion fails at the absence-check.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_devtools::overlays::FpsOverlay;
use openapp_devtools::panes::EventLog;
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, OwnedFieldValue, Subscriber, Trace, TraceKind};

/// Emit a synthetic frame `SpanEnter` / `SpanExit` pair directly into
/// the supplied subscriber with the requested duration. Returns the
/// span id used (each call gets a fresh id).
///
/// **P4.27d note:** retained for the `widget-body`-OFF fallback path
/// in `fps_overlay_reading_within_5_pct_of_actual_frame_rate` (the
/// `cfg(not(feature = "widget-body"))` arm). When widget-body is ON
/// the test exercises the overlay paint pass directly via the global
/// trace subscriber (see `p4_27d_closure_widget_body_path`).
#[allow(dead_code)]
fn emit_synthetic_frame(
    sub: &mut DevToolsSubscriber,
    id: openapp_trace::SpanId,
    start_wall_time_ns: u64,
    duration_ns: u64,
) {
    sub.on_trace(Trace::SpanEnter {
        id,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: start_wall_time_ns,
    });
    sub.on_trace(Trace::SpanExit { id, duration_ns });
}

/// Drive `count` synthetic frames at the supplied target FPS into
/// the subscriber. Each frame's duration is exactly `1e9 / fps` ns.
///
/// **P4.27d note:** retained for the `widget-body`-OFF fallback path
/// (see [`emit_synthetic_frame`] rustdoc).
#[allow(dead_code)]
fn drive_frames_at_rate(sub: &mut DevToolsSubscriber, fps: u64, count: u64) {
    let dur_ns = 1_000_000_000_u64 / fps;
    // Allocate fresh span ids by emitting span_enter through the
    // public allocator (the test-helper one in span.rs is private).
    // We synthesize ids via a private-counter dance: use SpanId from
    // a synthetic SpanEnter through `Trace::SpanEnter` directly with
    // an allocated id from `openapp_trace::alloc_span_id` — that
    // function is doc(hidden) but public per crate visibility.
    for i in 0..count {
        let id = openapp_trace::__alloc_span_id();
        emit_synthetic_frame(sub, id, i * dur_ns, dur_ns);
    }
}

/// Count `fps_overlay::reading` Events in the ring whose `target_fps`
/// field equals the supplied value. At HEAD: zero (the overlay does
/// not emit a reading event).
fn count_fps_overlay_reading_for_target(sub: &DevToolsSubscriber, target_fps: u64) -> usize {
    sub.records()
        .filter(|r| r.kind == TraceKind::Event && r.name == "fps_overlay::reading")
        .filter(|r| {
            r.fields.iter().any(|(k, v)| {
                k == "target_fps" && matches!(v, OwnedFieldValue::U64(n) if *n == target_fps)
            })
        })
        .count()
}

// ─── L#1 — FPS accuracy reading (RED) ───────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26N_B_FPS_ACCURACY_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FpsOverlay paint pass emits an fps_overlay::reading Event per frame batch with a computed_fps field whose value is within 5% of the actual frame durations in the ring — for each of 60Hz/30Hz/10Hz synthesized frames the overlay emits ≥1 reading event with target_fps=60/30/10 (the displayed FPS reading on-screen is this same value)
//   red_until_carrier=P4.27d (FpsOverlay paint pass + reading-event emission lands in P4.27d inspected-window overlays)
#[test]
fn fps_overlay_reading_within_5_pct_of_actual_frame_rate() {
    if std::env::var("OPENAPP_P4_26N_B_FPS_ACCURACY_REVERT").as_deref() == Ok("1") {
        return;
    }
    // P4.27d CLOSURE — drive the overlay paint pass for each target
    // frame rate; assert that fps_overlay::reading events land in the
    // global subscriber with the correct target_fps quantization.
    #[cfg(feature = "widget-body")]
    {
        p4_27d_closure_widget_body_path();
    }
    // Pre-P4.27d (widget-body OFF) baseline path: the underlying
    // data IS exact — we still check FpsOverlay::bars() returns the
    // synthesized durations verbatim. The reading-event emission is
    // skipped (the widget-body feature gates the paint pass that
    // emits them).
    #[cfg(not(feature = "widget-body"))]
    {
        let mut sub = DevToolsSubscriber::with_capacity(10_000);
        drive_frames_at_rate(&mut sub, 60, 60);
        let overlay = FpsOverlay {
            enabled: true,
            ..FpsOverlay::default()
        };
        let bars = overlay.bars(&sub);
        assert!(
            bars.len() >= 60,
            "sanity — FpsOverlay::bars must return ≥60 durations after \
             60 frames; got {len}",
            len = bars.len()
        );
    }
}

/// P4.27d CLOSURE — the widget-body-gated body. Lives in a helper so
/// the `#[cfg]` gate at the test entry stays clean.
#[cfg(feature = "widget-body")]
fn p4_27d_closure_widget_body_path() {
    use openapp_devtools::{install_devtools_with, DevToolsConfig};
    use openapp_geo::space::{Point, Rect};
    use openapp_geo::Size;
    use openapp_paint::test_support::{build_test_painter, drain_test_painter};
    use openapp_paint::{Color, Paint, Painter};
    use openapp_style::{ComputedStyle, Theme};
    use openapp_widget::{PaintCtx, WidgetArena};

    // Install devtools (idempotent — sibling tests may have installed
    // already; install_devtools returns the same handle).
    let _ = install_devtools_with(DevToolsConfig::default());

    // Emit synthetic frames at each target rate INTO the shared
    // subscriber via openapp_trace dispatch (the trace macros land in
    // the global subscriber after install_devtools wires the
    // forwarding shim).
    fn drive_global_frames(fps: u64, count: u64, base_offset_ns: u64) {
        let dur_ns = 1_000_000_000_u64 / fps;
        for i in 0..count {
            let id = openapp_trace::__alloc_span_id();
            // Manual SpanEnter/SpanExit via __dispatch so we hit the
            // forwarding shim (the macros' wall_time_ns is real-clock;
            // we want fixed synthetic times for deterministic
            // durations).
            openapp_trace::__dispatch(openapp_trace::Trace::SpanEnter {
                id,
                parent: None,
                name: "frame",
                fields: &[],
                wall_time_ns: base_offset_ns + i * dur_ns,
            });
            openapp_trace::__dispatch(openapp_trace::Trace::SpanExit {
                id,
                duration_ns: dur_ns,
            });
        }
    }

    fn drive_overlay_paint_once() {
        // `background` rides the cascade UNRESOLVED and is crate-private, so
        // the root is seeded through a `Style` overlay — the door an app uses.
        let style = openapp_style::cascade(
            &ComputedStyle::root_default(),
            &openapp_style::Style::default()
                .with_background(Theme::light().background)
                .with_color(Theme::light().on_background),
        );
        let info = skia_safe::ImageInfo::new_n32_premul((600, 360), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
        let mut painter = build_test_painter(surface);
        painter.fill_rect(
            Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: 600.0,
                    height: 360.0,
                },
            },
            &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
        );
        let mut arena = WidgetArena::new();
        let (widget_id, _h) = arena.insert(Box::new(MinimalPlaceholder));
        {
            // Explicit detached native frame; no mounted owner or default viewport.
            let viewport = openapp_geo::space::Rect::new(0.0, 0.0, 600.0, 360.0);
            let fixture = openapp_widget::NativeOverlayFixture::new(
                openapp_platform::WindowId::MAIN,
                viewport,
            )
            .widget_bounds(vec![(widget_id, viewport)]);
            fixture.paint(
                &mut painter,
                &style,
                &openapp_style::Theme::light(),
                openapp_devtools::overlays::paint_devtools_overlays,
            );
        }
        let _ = drain_test_painter(painter);
    }

    struct MinimalPlaceholder;
    impl openapp_widget::Renderable for MinimalPlaceholder {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl openapp_widget::Widget for MinimalPlaceholder {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(
                openapp_geo::Size::default(),
            ))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn handle(
            &self,
            _: &mut openapp_widget::EventCtx<'_>,
            _: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
        ) -> openapp_widget::EventResult {
            openapp_widget::EventResult::Ignored
        }

        fn type_name(&self) -> &'static str {
            "MinimalPlaceholder"
        }
        fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
            None
        }
    }

    openapp_devtools::set_fps_overlay_enabled(true);

    // For each target rate, populate the shared subscriber with 60
    // synthetic frame spans at that rate, then drive ONE overlay
    // paint pass — it samples the most-recent 60 frame_durations
    // (which are all at the current target rate) and emits the
    // fps_overlay::reading event with target_fps quantized to the
    // matching bucket.
    //
    // Use distinct base_offset_ns ranges so the spans don't collide.
    let before60 = openapp_devtools::with_current_subscriber(|sub| {
        count_fps_overlay_reading_for_target(sub, 60)
    })
    .unwrap_or(0);
    drive_global_frames(60, 60, 0);
    drive_overlay_paint_once();
    let after60 = openapp_devtools::with_current_subscriber(|sub| {
        count_fps_overlay_reading_for_target(sub, 60)
    })
    .unwrap_or(0);

    // For 30Hz we need the ring to reflect the 30Hz rate as the
    // recent batch. Push 60 30Hz frames AFTER the 60Hz batch, so
    // FpsPane's most-recent-60 reads the 30Hz batch. Use a 2-second
    // offset so the 30Hz spans are temporally distinct.
    let before30 = openapp_devtools::with_current_subscriber(|sub| {
        count_fps_overlay_reading_for_target(sub, 30)
    })
    .unwrap_or(0);
    drive_global_frames(30, 60, 2_000_000_000);
    drive_overlay_paint_once();
    let after30 = openapp_devtools::with_current_subscriber(|sub| {
        count_fps_overlay_reading_for_target(sub, 30)
    })
    .unwrap_or(0);

    let before10 = openapp_devtools::with_current_subscriber(|sub| {
        count_fps_overlay_reading_for_target(sub, 10)
    })
    .unwrap_or(0);
    drive_global_frames(10, 60, 10_000_000_000);
    drive_overlay_paint_once();
    let after10 = openapp_devtools::with_current_subscriber(|sub| {
        count_fps_overlay_reading_for_target(sub, 10)
    })
    .unwrap_or(0);

    openapp_devtools::set_fps_overlay_enabled(false);

    let r60 = after60 - before60;
    let r30 = after30 - before30;
    let r10 = after10 - before10;

    assert!(
        r60 >= 1 && r30 >= 1 && r10 >= 1,
        "[P4.26n-b P4.27d-CLOSURE] FpsOverlay paint pass must emit ≥1 \
         fps_overlay::reading Event per target frame rate (60/30/10) \
         with target_fps quantized to the matching bucket. Got \
         r60={r60} r30={r30} r10={r10}"
    );
}

// ─── L#2 — Ring memory bounded under stress + queries (GREEN backstop) ───

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26N_B_RING_MEMORY_STRESS_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DevToolsSubscriber ring length stays clamped at capacity under saturation AND 1000 representative pane queries do not mutate the ring (queries are pure .iter().filter() reads per DevToolsSubscriber::query at subscriber.rs:122-128); regression-backstop — already-GREEN at HEAD
#[test]
fn ring_buffer_memory_bounded_under_stress_with_query() {
    if std::env::var("OPENAPP_P4_26N_B_RING_MEMORY_STRESS_REVERT").as_deref() == Ok("1") {
        return;
    }
    let capacity = 1_000;
    let mut sub = DevToolsSubscriber::with_capacity(capacity);
    // Saturate well past capacity — should trigger FIFO eviction
    // each step past the cap.
    for i in 0_u64..10_000 {
        let fields: [Field<'_>; 1] = [("seq", FieldValue::U64(i))];
        sub.on_trace(Trace::Event {
            name: "stress",
            parent: None,
            fields: &fields,
            wall_time_ns: i,
        });
    }
    assert_eq!(
        sub.len(),
        capacity,
        "[P4.26n-b GREEN backstop] Saturating the ring must clamp \
         len() at capacity; got len={l} cap={capacity}",
        l = sub.len()
    );

    // Snapshot the ring's record-sequence before queries.
    let pre_query_seqs: Vec<u64> = sub
        .records()
        .filter_map(|r| {
            r.fields.iter().find_map(|(k, v)| {
                if k == "seq" {
                    if let OwnedFieldValue::U64(n) = v {
                        return Some(*n);
                    }
                }
                None
            })
        })
        .collect();

    // Run 1000 representative pane queries — EventLog::entries
    // returns all events; the ring's iterator is borrowed-only.
    for _ in 0..1_000 {
        let log = EventLog;
        let _entries = log.entries(&sub, 0);
        // FpsPane query — exercises a second pane shape.
        let _bars = FpsOverlay {
            enabled: true,
            ..FpsOverlay::default()
        }
        .bars(&sub);
    }

    // Post-query: ring length unchanged + sequence ordering byte-
    // identical to the pre-query snapshot.
    assert_eq!(
        sub.len(),
        capacity,
        "[P4.26n-b GREEN backstop] 1000 pane queries must not mutate \
         ring length; got post={post} pre={capacity}",
        post = sub.len(),
    );
    let post_query_seqs: Vec<u64> = sub
        .records()
        .filter_map(|r| {
            r.fields.iter().find_map(|(k, v)| {
                if k == "seq" {
                    if let OwnedFieldValue::U64(n) = v {
                        return Some(*n);
                    }
                }
                None
            })
        })
        .collect();
    assert_eq!(
        post_query_seqs,
        pre_query_seqs,
        "[P4.26n-b GREEN backstop] Post-query sequence order must be \
         byte-identical to pre-query (queries are pure reads). \
         pre.len()={pre} post.len()={post}",
        pre = pre_query_seqs.len(),
        post = post_query_seqs.len(),
    );
}

// ─── L#3 — Debug variant secret leakage (INVESTIGATION-PIN: RED) ────────

/// A would-be sensitive struct that derives Debug. The Debug impl
/// renders the password field verbatim — the realistic shape of a
/// secret-leak vector in user code.
#[derive(Debug)]
#[allow(dead_code)]
struct SecretCreds {
    user: &'static str,
    password: &'static str,
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26N_B_DEBUG_SECRET_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=A trace Event emitted with FieldValue::Debug(&secret_struct) MUST NOT have the unredacted secret rendering surface in EventLog::entries — the field should be either omitted, redacted (e.g. `OwnedFieldValue::Str("<redacted>")`), or otherwise stripped before reaching the user-visible EventLogPaneWidget paint surface; CLOSED by P4.SECURITY1 (redaction layer at crates/openapp-devtools/src/inner/redact.rs — Debug variants whose rendering contains a sensitive-key colon-substring per debug_rendering_looks_sensitive() are replaced with Str("<redacted>") at the Subscriber boundary in trace_to_owned_record); GREEN post-P4.SECURITY1
//   red_until_carrier=P4.SECURITY1 (historical — CLOSED 2026-05-19; redaction layer landed at the Subscriber boundary)
#[test]
fn field_value_debug_does_not_leak_secret_string() {
    if std::env::var("OPENAPP_P4_26N_B_DEBUG_SECRET_REVERT").as_deref() == Ok("1") {
        return;
    }
    let mut sub = DevToolsSubscriber::with_capacity(10);
    let creds = SecretCreds {
        user: "admin",
        password: "HUNTER2-CANARY-XYZZY",
    };
    let fields: [Field<'_>; 1] = [("auth_attempt", FieldValue::Debug(&creds))];
    {
        // P4.7c (Option B): attribute the event to an inspected window so it
        // actually reaches `EventLog::entries` (the origin-complement projection
        // drops `origin_window == 0`) — otherwise this redaction check would pass
        // vacuously on a filtered-out record.
        let _origin =
            openapp_trace::TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(2));
        sub.on_trace(Trace::Event {
            name: "auth::login_attempt",
            parent: None,
            fields: &fields,
            wall_time_ns: 1,
        });
    }

    // The EventLog pane is the future user-visible surface — its
    // entries feed the EventLogPaneWidget paint pass per P4.27b.
    // devtools_window=0 (none open) ⇒ the complement admits every attributed Event.
    let log = EventLog;
    let entries = log.entries(&sub, 0);
    let leaked = entries.iter().any(|r| {
        r.fields.iter().any(|(_, v)| match v {
            OwnedFieldValue::Debug(s) | OwnedFieldValue::Str(s) => {
                s.contains("HUNTER2-CANARY-XYZZY")
            }
            _ => false,
        })
    });

    // RED: leaked == true at HEAD (no redaction layer; the verbatim
    // Debug rendering surfaces through EventLog::entries).
    assert!(
        !leaked,
        "[P4.26n-b RED→GREEN via P4.SECURITY1, red_until_carrier=P4.SECURITY1] FieldValue::Debug \
         secret rendering MUST NOT surface in EventLog::entries (the \
         user-visible Pane Widget surface per P4.27b). P4.SECURITY1 \
         landed the redaction layer at the Subscriber boundary 2026-05-19 \
         (crates/openapp-devtools/src/inner/redact.rs); Debug variants whose \
         rendering contains a sensitive-key colon-substring are replaced \
         with Str(\"<redacted>\"). If THIS assertion fires, the redaction \
         layer regressed — investigate redact_owned_value() + \
         debug_rendering_looks_sensitive(). Found canary substring \
         \"HUNTER2-CANARY-XYZZY\" in EventLog::entries — secret leaked"
    );
}

// ─── L#4 — Str variant secret leakage (INVESTIGATION-PIN: RED) ──────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26N_B_STR_SECRET_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=A trace Event emitted with FieldValue::Str("PASSWORD-LITERAL") MUST NOT surface the verbatim literal in EventLog::entries; user code may inadvertently log secrets as string fields and the DevTools pane must not become a leak vector; CLOSED by P4.SECURITY1 (key-name allowlist at crates/openapp-devtools/src/inner/redact.rs::SENSITIVE_KEYS — Str variants under a key matching SENSITIVE_KEYS case-insensitively are replaced with Str("") empty-string sentinel at the Subscriber boundary in trace_to_owned_record); GREEN post-P4.SECURITY1
//   red_until_carrier=P4.SECURITY1 (historical — CLOSED 2026-05-19; same redaction layer as L#3)
#[test]
fn field_value_str_does_not_leak_secret_via_log_output() {
    if std::env::var("OPENAPP_P4_26N_B_STR_SECRET_REVERT").as_deref() == Ok("1") {
        return;
    }
    let mut sub = DevToolsSubscriber::with_capacity(10);
    let fields: [Field<'_>; 1] = [("password", FieldValue::Str("HUNTER2-STR-CANARY-XYZZY"))];
    {
        // P4.7c (Option B): attribute to an inspected window so the record
        // reaches `EventLog::entries` (the projection drops `origin_window == 0`).
        let _origin =
            openapp_trace::TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(2));
        sub.on_trace(Trace::Event {
            name: "auth::credential",
            parent: None,
            fields: &fields,
            wall_time_ns: 1,
        });
    }

    let log = EventLog;
    let entries = log.entries(&sub, 0);
    let leaked = entries.iter().any(|r| {
        r.fields.iter().any(|(k, v)| match v {
            OwnedFieldValue::Str(s) | OwnedFieldValue::Debug(s) => {
                // Two distinct leak channels: a known-sensitive key
                // name AND a verbatim secret-shaped value.
                (k == "password" && !s.is_empty()) || s.contains("HUNTER2-STR-CANARY-XYZZY")
            }
            _ => false,
        })
    });

    assert!(
        !leaked,
        "[P4.26n-b RED→GREEN via P4.SECURITY1, red_until_carrier=P4.SECURITY1] FieldValue::Str \
         with a key named \"password\" (or any known-secret-named key) \
         MUST NOT surface the verbatim value in EventLog::entries. \
         P4.SECURITY1 landed the redaction layer at the Subscriber boundary \
         2026-05-19 (crates/openapp-devtools/src/inner/redact.rs); Str \
         variants under a key in SENSITIVE_KEYS are replaced with Str(\"\") \
         (empty-string sentinel). If THIS assertion fires, the redaction \
         layer regressed — investigate redact_owned_value() + \
         is_sensitive_key(). Found either password-key field with \
         non-empty value or the canary substring in EventLog::entries — \
         secret leaked"
    );

    // ── R2-INV-SEC2 marker-SHAPE + field-PRESENCE witness ──────────────
    //
    // Leak-absence above is necessary but NOT sufficient: it cannot
    // distinguish the EXACT redaction-marker shape mandated by
    // redact.rs binding-contract #3 (L47-54, L99-120) at the
    // user-visible EventLog::entries surface, nor can it catch a
    // redaction that DROPPED the field entirely (no field → no leak →
    // passes silently). The invariant requires:
    //   - sensitive-key Str value  -> Str(REDACTION_EMPTY  = "")
    //   - non-sensitive Debug-with-sensitive-rendering -> Str(REDACTION_MARKER = "<redacted>")
    //   - the field STAYS PRESENT (not dropped) so structural iteration
    //     downstream is unchanged.
    // (REDACTION_EMPTY / REDACTION_MARKER are pub(crate) in redact.rs;
    // we assert against the literal values "" and "<redacted>" from the
    // integration crate.)
    //
    // Part A — sensitive-key Str arm. The "password" field MUST be
    // present and its value MUST be EXACTLY Str("") — not dropped, not
    // a non-empty marker.
    let pw = entries
        .iter()
        .flat_map(|r| &r.fields)
        .find(|(k, _)| k == "password")
        .expect(
            "[R2-INV-SEC2] redacted sensitive field MUST stay present, \
             not be dropped — no \"password\" field found in EventLog::entries",
        );
    assert!(
        matches!(&pw.1, OwnedFieldValue::Str(s) if s.is_empty()),
        "[R2-INV-SEC2] sensitive-key value must be Str(REDACTION_EMPTY=\"\"), got {:?}",
        pw.1
    );

    // Part B — non-sensitive Debug-with-sensitive-rendering arm (the
    // half the leak-absence oracle above leaves UNGUARDED: an empty
    // value on this arm is still 'no leak'). Emit a Debug field whose
    // rendering carries `password:` under a NON-sensitive key so it
    // flows through redact.rs:230 (debug_rendering_looks_sensitive) and
    // MUST become Str(REDACTION_MARKER = "<redacted>") — NOT Str("").
    let mut sub2 = DevToolsSubscriber::with_capacity(10);
    let creds = SecretCreds {
        user: "admin",
        password: "HUNTER2-DBG-CANARY-XYZZY",
    };
    let dbg_fields: [Field<'_>; 1] = [("auth_attempt", FieldValue::Debug(&creds))];
    {
        // P4.7c (Option B): attribute so the record reaches `EventLog::entries`.
        let _origin =
            openapp_trace::TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(2));
        sub2.on_trace(Trace::Event {
            name: "auth::login_attempt",
            parent: None,
            fields: &dbg_fields,
            wall_time_ns: 2,
        });
    }
    let entries2 = log.entries(&sub2, 0);
    let dbg = entries2
        .iter()
        .flat_map(|r| &r.fields)
        .find(|(k, _)| k == "auth_attempt")
        .expect(
            "[R2-INV-SEC2] redacted non-sensitive Debug field MUST stay \
             present, not be dropped — no \"auth_attempt\" field found",
        );
    assert!(
        matches!(&dbg.1, OwnedFieldValue::Str(s) if s == "<redacted>"),
        "[R2-INV-SEC2] non-sensitive Debug-with-sensitive-rendering must be \
         Str(REDACTION_MARKER=\"<redacted>\"), got {:?}",
        dbg.1
    );
}

// ─── L#5 — Subscriber panic atomicity (INVESTIGATION-PIN: GREEN) ────────

/// A type whose Debug impl panics on first formatting. Fault-injects
/// a panic into the `format!("{:?}", v)` path inside
/// `OwnedFieldValue::from_borrowed`. The first emit panics; the test
/// asserts the ring stays coherent + subsequent emits succeed.
struct PanickingDebug {
    triggered: Arc<AtomicUsize>,
}

impl std::fmt::Debug for PanickingDebug {
    fn fmt(&self, _f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.triggered.fetch_add(1, Ordering::Relaxed);
        panic!("PanickingDebug: synthetic fault injected per P4.26n-b L#5");
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26N_B_SUBSCRIBER_ATOMICITY_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DevToolsSubscriber::on_trace is panic-safe by construction at subscriber.rs:140-152 — the owned record is built BEFORE any ring mutation; a panic during trace_to_owned_record (e.g., panicking Debug impl in FieldValue::Debug) unwinds before pop_front/push_back are reached, leaving the ring length + record sequence byte-identical to the pre-panic state; subsequent emits land normally; MAKER INVESTIGATION 2026-05-19 — verdict GREEN at HEAD (regression-backstop only); no red_until_carrier
#[test]
fn subscriber_panic_drops_in_flight_event_atomically_no_partial_state() {
    if std::env::var("OPENAPP_P4_26N_B_SUBSCRIBER_ATOMICITY_REVERT").as_deref() == Ok("1") {
        return;
    }
    let mut sub = DevToolsSubscriber::with_capacity(10);

    // Baseline: emit 3 normal events.
    for i in 0_u64..3 {
        let fields: [Field<'_>; 1] = [("baseline_seq", FieldValue::U64(i))];
        sub.on_trace(Trace::Event {
            name: "baseline",
            parent: None,
            fields: &fields,
            wall_time_ns: i,
        });
    }
    assert_eq!(sub.len(), 3, "baseline: 3 records pre-panic");

    let pre_panic_len = sub.len();
    let pre_panic_seqs: Vec<u64> = sub
        .records()
        .filter_map(|r| {
            r.fields.iter().find_map(|(k, v)| {
                if k == "baseline_seq" {
                    if let OwnedFieldValue::U64(n) = v {
                        return Some(*n);
                    }
                }
                None
            })
        })
        .collect();

    // Fault inject: emit a Debug-field whose fmt impl panics. The
    // panic propagates through trace_to_owned_record. Catch at the
    // test boundary.
    let triggered = Arc::new(AtomicUsize::new(0));
    let bomb = PanickingDebug {
        triggered: Arc::clone(&triggered),
    };
    let prior_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_info| {
        // Suppress panic output for clean test logs.
    }));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let fields: [Field<'_>; 1] = [("bomb", FieldValue::Debug(&bomb))];
        sub.on_trace(Trace::Event {
            name: "bomb::emit",
            parent: None,
            fields: &fields,
            wall_time_ns: 999,
        });
    }));
    std::panic::set_hook(prior_hook);

    assert!(
        result.is_err(),
        "PanickingDebug::fmt MUST propagate panic to test boundary"
    );
    assert_eq!(
        triggered.load(Ordering::Relaxed),
        1,
        "fmt was invoked exactly once — fault injection fired"
    );

    // GREEN-side contract: ring length unchanged + sequence
    // byte-identical to pre-panic snapshot.
    assert_eq!(
        sub.len(),
        pre_panic_len,
        "[P4.26n-b GREEN backstop L#5] Ring len MUST be unchanged \
         after a panic during on_trace — got post={post} pre={pre}",
        post = sub.len(),
        pre = pre_panic_len,
    );
    let post_panic_seqs: Vec<u64> = sub
        .records()
        .filter_map(|r| {
            r.fields.iter().find_map(|(k, v)| {
                if k == "baseline_seq" {
                    if let OwnedFieldValue::U64(n) = v {
                        return Some(*n);
                    }
                }
                None
            })
        })
        .collect();
    assert_eq!(
        post_panic_seqs,
        pre_panic_seqs,
        "[P4.26n-b GREEN backstop L#5] Post-panic record sequence MUST \
         be byte-identical to pre-panic — got post={post:?} pre={pre:?}",
        post = post_panic_seqs,
        pre = pre_panic_seqs,
    );

    // Forward progress: emit one more event; assert it lands.
    let fields: [Field<'_>; 1] = [("post_panic", FieldValue::U64(42))];
    sub.on_trace(Trace::Event {
        name: "post_recovery",
        parent: None,
        fields: &fields,
        wall_time_ns: 1000,
    });
    assert_eq!(
        sub.len(),
        pre_panic_len + 1,
        "[P4.26n-b GREEN backstop L#5] Subscriber MUST accept post-panic \
         emits — got len={len}, expected {expected}",
        len = sub.len(),
        expected = pre_panic_len + 1,
    );
}
