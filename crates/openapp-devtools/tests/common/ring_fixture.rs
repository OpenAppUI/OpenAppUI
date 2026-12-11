//! **w5-68 — ring fixtures: the known record list a data-bearing golden
//! renders.**
//!
//! A DevTools golden never renders the live ring: the runtime's internal span
//! set, allocation counts, source lines and the synthetic clock would all be
//! pinned by it, and every unrelated source edit would redraw it. A test drives
//! its live producer (keeping its structural assertions on the live ring),
//! then renders its golden from a checked-in fixture under
//! `tests/goldens/fixtures/<name>.ring`, replayed onto the fixture ring
//! (`set_fixture_ring_for_test` + `push_record_for_test`).
//!
//! `UPDATE_RING_FIXTURES=1` re-captures a fixture from the live ring the drive
//! just produced — stored in its CANONICAL form (dense ids, `<src>:0`,
//! ordinal timestamps), so a re-capture diff shows only what the scene's trace
//! really changed. Re-capture deliberately, like a golden bless, and name the
//! cause.
//!
//! Format: one record per line, tab-separated
//! `kind id parent name wall_time_ns duration_ns origin_window [key=T:value]…`
//! (`kind` ∈ `E`/`S`/`X`, `-` for an absent id / duration; `T` ∈ `u`/`i`/`f`/
//! `b`/`s`/`d`), with `%`, tab, CR and LF percent-escaped in names and values.

use std::num::NonZeroU64;
use std::path::PathBuf;

use openapp_devtools::{push_record_for_test, set_fixture_ring_for_test, with_current_subscriber};
use openapp_trace::{OwnedFieldValue, SpanId, TraceKind, TraceRecord};

const HEADER: &str = "# openapp-devtools ring fixture v1 — one TraceRecord per line (see tests/common/ring_fixture.rs)";

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/goldens/fixtures")
        .join(format!("{name}.ring"))
}

fn recapture() -> bool {
    matches!(
        std::env::var("UPDATE_RING_FIXTURES").as_deref(),
        Ok("1" | "true" | "yes")
    )
}

/// The record list fixture `name` holds. Under `UPDATE_RING_FIXTURES=1` it is
/// first re-captured from the live ring the caller's drive just produced.
///
/// # Panics
///
/// Panics when the fixture is missing (naming the re-capture command) or
/// malformed.
pub fn capture_or_load(name: &str) -> Vec<TraceRecord> {
    let path = fixture_path(name);
    if recapture() {
        let live: Vec<TraceRecord> =
            with_current_subscriber(|s| s.records().cloned().collect()).unwrap_or_default();
        assert!(
            !live.is_empty(),
            "ring fixture {name}: the live drive left an empty ring — nothing to capture"
        );
        // Canonicalise through the ring's own ingest, then read it back.
        replay(&live);
        let canonical: Vec<TraceRecord> =
            with_current_subscriber(|s| s.records().cloned().collect()).unwrap_or_default();
        let mut text = String::from(HEADER);
        text.push('\n');
        for r in &canonical {
            text.push_str(&encode(r));
            text.push('\n');
        }
        std::fs::create_dir_all(path.parent().expect("fixture dir")).expect("create fixture dir");
        std::fs::write(&path, text).expect("write ring fixture");
    }
    load(name)
}

/// The record list fixture `name` holds — for a test with no live drive of
/// its own (it renders another test's captured scene; never re-captures).
///
/// # Panics
///
/// Panics when the fixture is missing or malformed.
pub fn load(name: &str) -> Vec<TraceRecord> {
    let path = fixture_path(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "ring fixture {name} missing at {} ({e}) — capture it with UPDATE_RING_FIXTURES=1 \
             after reviewing the live drive",
            path.display()
        )
    });
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .enumerate()
        .map(|(i, l)| {
            decode(l).unwrap_or_else(|e| panic!("ring fixture {name} line {}: {e}", i + 2))
        })
        .collect()
}

/// The signal a scene's producer wrote from a paint body: the `signal` of the
/// first `signal::set` event whose parent is a `widget::paint` span. (The last
/// `signal::set` in a scene is harness noise — a window-size sync, a
/// scrollbar-autohide deadline — never the producer's write.)
pub fn paint_written_signal(records: &[TraceRecord]) -> Option<u64> {
    let paint_spans: std::collections::HashSet<u64> = records
        .iter()
        .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::paint")
        .filter_map(|r| r.id.map(SpanId::as_u64))
        .collect();
    records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "signal::set")
        .filter(|r| r.parent.is_some_and(|p| paint_spans.contains(&p.as_u64())))
        .find_map(|r| {
            r.fields.iter().find_map(|(k, v)| match (k.as_str(), v) {
                ("signal", OwnedFieldValue::U64(n)) => Some(*n),
                _ => None,
            })
        })
}

/// Render `records` and nothing else: the fixture ring, emptied, then fed.
pub fn replay(records: &[TraceRecord]) {
    set_fixture_ring_for_test(true);
    for r in records {
        push_record_for_test(r.clone());
    }
}

fn esc(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\t', "%09")
        .replace('\n', "%0A")
        .replace('\r', "%0D")
}

fn unesc(s: &str) -> String {
    s.replace("%09", "\t")
        .replace("%0A", "\n")
        .replace("%0D", "\r")
        .replace("%25", "%")
}

fn opt(n: Option<u64>) -> String {
    n.map_or_else(|| "-".to_owned(), |n| n.to_string())
}

fn encode(r: &TraceRecord) -> String {
    let kind = match r.kind {
        TraceKind::Event => "E",
        TraceKind::SpanEnter => "S",
        TraceKind::SpanExit => "X",
    };
    let mut line = format!(
        "{kind}\t{}\t{}\t{}\t{}\t{}\t{}",
        opt(r.id.map(SpanId::as_u64)),
        opt(r.parent.map(SpanId::as_u64)),
        esc(&r.name),
        r.wall_time_ns,
        opt(r.duration_ns),
        r.origin_window.raw()
    );
    for (k, v) in &r.fields {
        let (t, value) = match v {
            OwnedFieldValue::U64(n) => ("u", n.to_string()),
            OwnedFieldValue::I64(n) => ("i", n.to_string()),
            OwnedFieldValue::F64(n) => ("f", format!("{n:?}")),
            OwnedFieldValue::Bool(b) => ("b", b.to_string()),
            OwnedFieldValue::Str(s) => ("s", esc(s)),
            OwnedFieldValue::Debug(s) => ("d", esc(s)),
        };
        line.push_str(&format!("\t{}={t}:{value}", esc(k)));
    }
    line
}

fn decode(line: &str) -> Result<TraceRecord, String> {
    let cols: Vec<&str> = line.split('\t').collect();
    if cols.len() < 7 {
        return Err(format!("expected ≥ 7 columns, got {}", cols.len()));
    }
    let kind = match cols[0] {
        "E" => TraceKind::Event,
        "S" => TraceKind::SpanEnter,
        "X" => TraceKind::SpanExit,
        k => return Err(format!("unknown kind {k:?}")),
    };
    let num = |s: &str| s.parse::<u64>().map_err(|e| format!("{s:?}: {e}"));
    let opt_num = |s: &str| if s == "-" { Ok(None) } else { num(s).map(Some) };
    let span = |s: &str| -> Result<Option<SpanId>, String> {
        Ok(opt_num(s)?.map(|n| {
            SpanId::__from_ordinal_for_test(NonZeroU64::new(n).expect("span ids are non-zero"))
        }))
    };
    let mut fields = Vec::new();
    for f in &cols[7..] {
        let (k, rest) = f
            .split_once('=')
            .ok_or_else(|| format!("field {f:?} has no '='"))?;
        let (t, v) = rest
            .split_once(':')
            .ok_or_else(|| format!("field {f:?} has no type"))?;
        let value = match t {
            "u" => OwnedFieldValue::U64(num(v)?),
            "i" => OwnedFieldValue::I64(v.parse().map_err(|e| format!("{v:?}: {e}"))?),
            "f" => OwnedFieldValue::F64(v.parse().map_err(|e| format!("{v:?}: {e}"))?),
            "b" => OwnedFieldValue::Bool(v.parse().map_err(|e| format!("{v:?}: {e}"))?),
            "s" => OwnedFieldValue::Str(unesc(v)),
            "d" => OwnedFieldValue::Debug(unesc(v)),
            t => return Err(format!("unknown field type {t:?}")),
        };
        fields.push((unesc(k), value));
    }
    Ok(TraceRecord::new(kind, unesc(cols[3]))
        .with_id(span(cols[1])?)
        .with_parent(span(cols[2])?)
        .with_fields(fields)
        .with_wall_time_ns(num(cols[4])?)
        .with_duration_ns(opt_num(cols[5])?)
        .with_origin_window(openapp_trace::TraceOrigin::from_raw(num(cols[6])?)))
}

/// Replay the checked-in values against a live reader's actual signal id.
/// This mapping changes only the producer identity, preserving every
/// record's value, time, source and parent; no owner publication is
/// fabricated.
pub fn replay_with_live_signal(
    records: &[TraceRecord],
    recorded: u64,
    live: u64,
) -> openapp_trace::DevToolsScopeGuard {
    assert!(records.iter().any(|record| record
        .fields
        .iter()
        .any(|(key, value)| key == "signal"
            && matches!(value,OwnedFieldValue::U64(id) if *id==recorded))));
    let guard = openapp_trace::DevToolsScopeGuard::new();
    set_fixture_ring_for_test(false);
    openapp_devtools::current_subscriber_handle()
        .unwrap()
        .lock()
        .unwrap()
        .clear();
    for record in records {
        let mut record = record.clone();
        for (key, value) in &mut record.fields {
            if key == "signal" && matches!(value,OwnedFieldValue::U64(id) if *id==recorded) {
                *value = OwnedFieldValue::U64(live);
            }
        }
        push_record_for_test(record);
    }
    guard
}
