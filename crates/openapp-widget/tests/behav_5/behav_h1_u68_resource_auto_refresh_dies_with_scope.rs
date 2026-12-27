//! **Heat 1 / U6-8 — a `Resource`'s auto-refresh dies with the `Resource`.**
//!
//! `OwnedRead::auto_refresh(Some(p))` returns a caller-owned
//! [`IntervalHandle`](openapp_widget::IntervalHandle) (the ruling keeps that
//! shape). Before U6-8 the interval action had no liveness check: a handle kept
//! past the `Resource`'s owning scope (stored "beside the Resource" in
//! long-lived state, as the old rustdoc advised) kept bumping the generation,
//! writing `Loading` and calling the user's fetcher — a real request whose
//! answer the completion's `alive` gate then threw away. The door: the action
//! returns early and DISARMS once `alive` is false, before the generation bump
//! and before `fetcher()`.
//!
//! The arms:
//! - **behavioural** — under the headless harness, `OwnedRead::new_in_scope` +
//!   `auto_refresh(Some(P))` inside a scope, the handle kept OUTSIDE it; the
//!   fetcher runs on each period while the scope lives (non-vacuity), and after
//!   the scope drops, five more periods leave the fetch count unchanged.
//!   (RED at base: +5.)
//! - **source (AP#15)** — no `effect(` body in `crates/*/src` that reads no
//!   signal and only borrows a captured guard (`let _ = &guard;`), outside the
//!   one crate-private scope-owned guard helper. Each finding is `file:line`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::resource_fixture;
use resource_fixture::OwnedRead;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use openapp_async::LocalBoxFuture;
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::SignalScope;
use openapp_widget::{Loadable, PaintCtx, Renderable, Widget, WidgetApp};

use openapp_test_worker::on_main;

struct InertBody;

impl Renderable for InertBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Accepts the fetch futures and drops them: the witness counts fetcher
/// CALLS (synchronous at each kick), not completions.
struct DropSpawner;
impl openapp_async::Spawner for DropSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        drop(fut);
    }
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("the witness never spawns blocking work");
    }
}

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};
const PERIOD: Duration = Duration::from_millis(100);

fn harness() -> HeadlessHarness<WidgetApp> {
    openapp_widget::test_support::MountSpec::new(VIEWPORT)
        .unpainted()
        .install(WidgetApp::new(|| WidgetApp::root(InertBody)))
}

/// Advance the harness clock `n` periods, one period per step (each step is a
/// real tick, so a due interval fires once per step).
fn advance_periods(h: &mut HeadlessHarness<WidgetApp>, n: u32) {
    for _ in 0..n {
        let _ = h.advance(PERIOD);
    }
}

// SEAM-TEST-TAXONOMY: cell=D4 × L4; kind=behavioural; mechanism=a Resource built new_in_scope with auto_refresh(Some(P)) inside the scope stops calling its fetcher once the scope drops, although the caller keeps the IntervalHandle (the interval action is gated on the Resource's alive flag and disarms)
#[test]
fn a_kept_auto_refresh_handle_fetches_nothing_after_its_resource_scope_drops() {
    on_main(|| {
        // The fetcher runs synchronously at each kick; its future is spawned
        // and never needs to resolve here.
        openapp_async::install_spawner(std::sync::Arc::new(DropSpawner));
        let mut h = harness();
        let _ = h.tick();
        let fetches = Rc::new(Cell::new(0u32));
        let scope = SignalScope::new();
        let (resource, handle) = {
            let fetches = Rc::clone(&fetches);
            scope.run(|| {
                let resource = OwnedRead::<u32, String>::new_in_scope(&scope, move || {
                    fetches.set(fetches.get() + 1);
                    Box::pin(async { Loadable::Ready(7u32) }) as LocalBoxFuture<'static, _>
                });
                let handle = resource.auto_refresh(Some(PERIOD));
                (resource, handle)
            })
        };
        // The eager first kick, then the live interval: the fetcher runs each
        // period while the scope lives.
        advance_periods(&mut h, 3);
        let live = fetches.get();
        assert!(
            live >= 3,
            "[U6-8 non-vacuity] while the scope lives, auto_refresh(Some(P)) fetches every period (got {live} fetches after the first kick + 3 periods)"
        );
        // Retire the Resource through its scope; the caller still holds the
        // IntervalHandle (and the Resource value itself).
        drop(scope);
        let at_drop = fetches.get();
        advance_periods(&mut h, 5);
        let after = fetches.get();
        assert_eq!(
            after, at_drop,
            "[U6-8] the Resource's scope was dropped: its kept auto_refresh handle must fetch nothing more, \
             yet 5 periods called the fetcher {} more time(s)",
            after - at_drop
        );
        drop(handle);
        drop(resource);
    });
}

// ── The source arm ──────────────────────────────────────────────────────────

fn crates_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf()
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.map(|e| e.unwrap().path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Strip `//` comments line by line (string literals with `//` are rare in
/// effect bodies; the census only reads closure bodies).
fn uncommented(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Every `effect(` call in `src` whose closure body is ONLY `let _ = &<ident>;`
/// statements (a dummy effect that reads nothing and exists to own a guard),
/// as 1-based line numbers. `effect(` must be the free fn or its guarded twin
/// `guarded_effect(` (not `root_effect(`, `side_effect(`), and the helpers' own
/// bodies are exempt by name: a line inside `fn scope_owned_guard` or
/// `fn guarded_scope_owned_guard` is skipped.
fn guard_only_effects(src: &str) -> Vec<usize> {
    let code = uncommented(src);
    let mut out = Vec::new();
    for (at, _) in code.match_indices("effect(") {
        let head = code[..at].strip_suffix("guarded_").unwrap_or(&code[..at]);
        let before = head.chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let rest = &code[at + "effect(".len()..];
        let rest = rest.trim_start();
        let Some(rest) = rest
            .strip_prefix("move")
            .map(str::trim_start)
            .or(Some(rest))
        else {
            continue;
        };
        let Some(rest) = rest.strip_prefix("||") else {
            continue;
        };
        let Some(body) = rest.trim_start().strip_prefix('{') else {
            continue;
        };
        let Some(end) = body.find('}') else { continue };
        let stmts: Vec<&str> = body[..end]
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let only_guard_borrows = !stmts.is_empty()
            && stmts.iter().all(|s| {
                s.strip_prefix("let _ = &").is_some_and(|id| {
                    !id.is_empty() && id.chars().all(|c| c.is_alphanumeric() || c == '_')
                })
            });
        if !only_guard_borrows {
            continue;
        }
        let line = code[..at].matches('\n').count() + 1;
        // The one helper may own the idiom.
        let enclosing_fn = code[..at].rfind("fn ").map(|i| &code[i..]).unwrap_or("");
        if enclosing_fn.starts_with("fn scope_owned_guard")
            || enclosing_fn.starts_with("fn guarded_scope_owned_guard")
        {
            continue;
        }
        out.push(line);
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D4 × L4; kind=structural; mechanism=no effect( body in crates/*/src reads no signal and only borrows a captured guard outside the one crate-private scope-owned guard helper (the three hand-written AutohideTimerCanceller / AutoScrollTimerCanceller / ResourceDisposalGuard anchors fold onto it)
#[test]
fn no_hand_written_guard_only_effect_outside_the_helper() {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(crates_dir()).expect("read crates/") {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            rs_files(&src, &mut files);
        }
    }
    assert!(
        files.len() > 200,
        "the census reads crates/*/src ({} files)",
        files.len()
    );
    let mut findings = Vec::new();
    for f in &files {
        let src = std::fs::read_to_string(f).unwrap();
        let rel = f
            .strip_prefix(crates_dir())
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        for line in guard_only_effects(&src) {
            findings.push(format!("crates/{rel}:{line}"));
        }
    }
    assert!(
        findings.is_empty(),
        "[U6-8 source] {} hand-written guard-only effect(s) — use the one scope-owned guard helper:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D4 × L4; kind=structural; mechanism=the U6-8 guard-only-effect detector reports a dummy effect owning a guard (move and non-move, multi-line) and passes an effect that reads a signal, a root_effect, and the helper's own body
#[test]
fn the_guard_only_effect_detector_sees_every_shape() {
    let src = r#"fn a() {
    effect(move || {
        let _ = &canceller;
    })
    .persist();
}
fn b() {
    let h = effect(|| { let _ = &guard; });
}
fn c() {
    effect(move || {
        let v = input.get();
        let _ = &guard;
    });
    root_effect(move || { let _ = &g; });
}
fn scope_owned_guard<G: 'static>(guard: G) -> EffectHandle {
    effect(move || {
        let _ = &guard;
    })
}
"#;
    assert_eq!(
        guard_only_effects(src),
        vec![2, 8],
        "[U6-8 detector self-test]"
    );
}
