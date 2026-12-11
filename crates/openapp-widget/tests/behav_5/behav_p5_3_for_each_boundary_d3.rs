//! phase5.3 p5-3-10 — **B16 boundary (D3)** — `for_each` consumes a
//! `Signal<Vec<T>>` / iterator ONLY; it does NOT bridge a `VecModel` /
//! `Subscription`, and the crate that hosts it (`openapp-widget`) carries NO
//! `openapp-model` dependency edge (PLAN §6 / RED_TEAM_AND_OPEN_DECISIONS.md D3).
//!
//! ## D3 (the decision this card OWNS via B16)
//!
//! VERBATIM: "`for_each` consumes `Signal<Vec<T>>` / iterator ONLY (it does NOT
//! bridge `VecModel`/`Subscription` — the two reactivity channels stay distinct)."
//! The Phase-D Model-view widgets (`VirtualList`/`ListView`/`TableView`,
//! p5-3-14/15/16) consume the `openapp-model` `Subscription` channel on the OTHER
//! side of this boundary — they are a SEPARATE deliverable, NOT reached through
//! `for_each`. This witness pins ONLY the `for_each` side of D3.
//!
//! ## The observable (band-aid-immune — two falsifiable arms)
//!
//!   (a) **Usage proof.** A `#[test]` drives the PUBLIC `for_each` over a real
//!       `openapp_signals::Signal<Vec<T>>`, building rows + reconciling on a
//!       collection write — using ONLY the `openapp-signals` channel + the
//!       `openapp-widget` node. The file does NOT `use openapp_model::*`; it
//!       cannot, because `openapp-widget` has no `openapp-model` dependency, so
//!       this is a COMPILE-and-RUN proof that `for_each`'s source type is a
//!       `Signal<Vec<T>>`, NOT a `VecModel`/`Subscription`.
//!   (b) **Manifest-presence assertion** (the source-presence idiom). Read
//!       `crates/openapp-widget/Cargo.toml` at runtime, STRIP comments (so an
//!       `openapp-model` mention in a `#` comment cannot false-RED it), and assert
//!       NO `openapp-model` / `openapp_model` dependency line is present. This is
//!       genuinely FALSIFIABLE: a future maker who adds an `openapp-model` edge to
//!       bridge the Model channel into `for_each` flips it RED.
//!
//! ## AP#18 revert-replay
//!
//! Adding an `openapp-model` dependency edge to `crates/openapp-widget/Cargo.toml`
//! (the D3-violating change) must re-RED arm (b). The manifest assertion tracks
//! the genuine dependency-graph edge, not a proxy.
//!
//! ## Registry
//! docs/build/phase5.3-ReactiveSubtree/INDEX.md (B16).
//!
//! DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. RED until p5-3-09's `for_each` lands (arm (a) cannot drive an
//! absent node); arm (b) is the standing D3 anti-drift guard.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{for_each, ForEach, PaintCtx, Renderable, Runtime, Widget};

// ── `on_main` single-worker serializer (canonical template) ──────────────────

use openapp_test_worker::on_main;

// ── Manifest comment-stripper (the source-presence idiom) ────────────────────

/// Strip `#`-style line comments from a TOML manifest before matching, so an
/// `openapp-model` mention inside a `# comment` can never false-RED arm (b).
fn strip_toml_comments(src: &str) -> String {
    src.lines()
        .map(|line| match line.find('#') {
            Some(idx) => &line[..idx],
            None => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Drop every `[dev-dependencies]` table (including its `[target.*.dev-dependencies]`
/// variants) from a (comment-stripped) `Cargo.toml`, leaving only the BUILD-graph
/// portion. Dev-deps are test-only and non-transitive, so the D3 "no `openapp-model`
/// edge" guard must not count them. A section runs from its `[...]` header up to the
/// next `[...]` header (or EOF). The leading material before the first header (the
/// `[package]`-less preamble of `[...]`-tables) is preserved.
fn strip_dev_dependency_sections(manifest: &str) -> String {
    let mut out = String::with_capacity(manifest.len());
    let mut in_dev_section = false;
    for line in manifest.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('[') {
            // A new table header decides inclusion for the lines that follow.
            let header = trimmed.trim_start_matches('[').trim_end();
            in_dev_section = header.contains("dev-dependencies");
        }
        if !in_dev_section {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn read_manifest_relative(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("B16: expected manifest at {abs} ({e}) — re-anchor if moved"))
}

// ── A trivial row leaf (arm (a) drives real rows through the node) ───────────

struct RowLeaf;
impl Renderable for RowLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RowLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 1.0,
            height: 1.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RowLeaf"
    }
}

fn row_ids(rt: &Runtime, node_id: WidgetId) -> Vec<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id).expect("node resident");
    let node = (w as &dyn ::std::any::Any)
        .downcast_ref::<ForEach<u64>>()
        .expect("node is ForEach<u64>");
    let mut out = Vec::new();
    node.children(&mut out);
    out
}

// ══════════════════════════════════════════════════════════════════════
// Arm (a) — USAGE PROOF: `for_each` is driven by a `Signal<Vec<T>>`, the
//           openapp-signals channel — NOT a VecModel/Subscription.
// ══════════════════════════════════════════════════════════════════════

#[test]
fn b16_for_each_consumes_a_signal_vec_not_a_vec_model() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The SOURCE is an `openapp_signals::Signal<Vec<T>>` — the signals
            // channel. There is NO `openapp_model::VecModel` / `Subscription`
            // anywhere here (the crate cannot even name those types — it has no
            // `openapp-model` dep), so this compiling + running is itself the
            // proof that `for_each`'s source type is `Signal<Vec<T>>`.
            let items: Signal<Vec<u64>> = Signal::new(vec![10, 20, 30]);

            let node: ForEach<u64> = for_each(
                {
                    let items = items.clone();
                    move || items.get()
                },
                |k: &u64| *k,
                |_k: &u64| RowLeaf,
            );

            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
            let mut painter = MockPainter::new();
            let (node_id, _h) = rt.arena_mut().insert_dyn(Box::new(node));
            rt.set_root(node_id);
            let queue = rt.reactive_rebuild_queue_clone_for_test();
            {
                let arena_ref = rt.arena();
                let w = arena_ref.get(node_id).expect("node resident");
                let node = (w as &dyn ::std::any::Any)
                    .downcast_ref::<ForEach<u64>>()
                    .expect("node is ForEach<u64>");
                node.finalize(queue);
            }

            // Settle, then drive a Signal write — the SIGNALS channel re-keys the
            // list. (A VecModel/Subscription would be a different API entirely.)
            for _ in 0..2 {
                rt.tick(
                    &[],
                    Size {
                        width: 100.0,
                        height: 100.0,
                    },
                    &mut painter,
                );
            }
            assert_eq!(
                row_ids(&rt, node_id).len(),
                3,
                "B16(a): 3 rows from the Signal<Vec>"
            );

            items.set(vec![10, 20, 30, 40]);
            for _ in 0..2 {
                rt.tick(
                    &[],
                    Size {
                        width: 100.0,
                        height: 100.0,
                    },
                    &mut painter,
                );
            }
            rt.drain_drop_queue_for_test_support();
            for _ in 0..2 {
                rt.tick(
                    &[],
                    Size {
                        width: 100.0,
                        height: 100.0,
                    },
                    &mut painter,
                );
            }
            assert_eq!(
                row_ids(&rt, node_id).len(),
                4,
                "B16(a): a `Signal<Vec<T>>` write must drive `for_each` (the signals \
                 channel feeds it — NOT a VecModel/Subscription)"
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════
// Arm (b) — MANIFEST-PRESENCE: openapp-widget (and openapp-widgets, which
//           hosts the per-item widgets) carry NO openapp-model dep edge.
// ══════════════════════════════════════════════════════════════════════

#[test]
fn b16_openapp_widget_manifest_has_no_openapp_model_dependency_edge() {
    // `openapp-widget` — the crate that hosts `for_each` / `ForEach`.
    //
    // The load-bearing invariant is "no `openapp-model` BUILD-GRAPH edge" — i.e.
    // no entry under `[dependencies]` / `[build-dependencies]` (or their
    // `[target.*]` variants). A `[dev-dependencies]` entry is NOT a build-graph
    // edge: dev-deps are test-only and NON-transitive, so they cannot bridge the
    // Model channel into shipped `for_each` code. P4.7c B1 legitimately needs
    // exactly such a dev-dep (the `seam_b1_shared_model_wakes_all_rendering_windows`
    // witness mounts a shared `ListModel`), so this arm scans the build-graph
    // sections ONLY — a real (non-dev) edge still re-REDs it (AP#18).
    // ── RE-POINTED at w5-170 (coordinator ruling), with the edge named. ──
    //
    // The one `openapp-model` build-graph edge has one purpose:
    // `RowKeys::shared_order` (items.rs) hands a view's row
    // order to the keyed selection as an `openapp_model::OrderSnapshot`, so a
    // shift-click range is stored over it without a copy. The edge is pinned
    // to that purpose: the build-graph sections carry ONE featureless entry,
    // and live (comment-stripped) src names `openapp_model` ONLY in items.rs
    // and ONLY as `openapp_model::OrderSnapshot`. Any other use of the edge —
    // a `VecModel`/`Subscription` bridged into `for_each`, a feature turned on
    // in shipped code — re-REDs this (AP#18).
    let widget_manifest =
        strip_dev_dependency_sections(&strip_toml_comments(&read_manifest_relative("Cargo.toml")));
    let edges: Vec<&str> = widget_manifest
        .lines()
        .map(str::trim)
        .filter(|line| line.contains("openapp-model") || line.contains("openapp_model"))
        .collect();
    assert_eq!(
        edges,
        vec!["openapp-model    = { workspace = true }"],
        "B16(b) D3 (re-pointed at w5-170): crates/openapp-widget/Cargo.toml carries exactly ONE \
         featureless `openapp-model` build-graph edge — the w5-170 OrderSnapshot edge"
    );
    let src_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src_dir, &mut files);
    files.sort();
    let mut uses = Vec::new();
    for file in &files {
        let live = strip_rust_comments(&std::fs::read_to_string(file).expect("readable src"));
        let rel = file
            .strip_prefix(&src_dir)
            .unwrap_or(file)
            .display()
            .to_string();
        let mut rest = live.as_str();
        while let Some(at) = rest.find("openapp_model") {
            let tail = &rest[at..];
            let path: String = tail
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':')
                .collect();
            uses.push(format!("{rel}: {path}"));
            rest = &tail["openapp_model".len()..];
        }
    }
    assert_eq!(
        uses,
        vec!["items.rs: openapp_model::OrderSnapshot"],
        "B16(b) D3 (re-pointed at w5-170): openapp-widget's src may name `openapp_model` ONLY for \
         `RowKeys::shared_order`'s `OrderSnapshot` (items.rs) — the `for_each` host crate keeps the \
         Model channel out of everything else"
    );

    // ── RE-POINTED at p5-3-14 (the VirtualList card), with an honest note. ──
    //
    // The original second arm asserted that `crates/openapp-widgets/Cargo.toml`
    // (the sibling widget-LIBRARY crate, plural) carries NO `openapp-model` edge.
    // That premise was written by p5-3-09/10 under the assumption that the
    // Phase-D Model-view widgets would NOT live in `openapp-widgets`. They DO:
    // p5-3-14 lands `VirtualList` in `crates/openapp-widgets/src/virtual_list/`,
    // which LEGITIMATELY consumes the `openapp-model` `Subscription` channel (D3
    // PROMOTED the Phase-D widgets in-scope), so `openapp-widgets` now carries
    // that edge BY DESIGN. This file's OWN header already scopes it to "ONLY the
    // `for_each` side of D3" (lines 10-13: the Phase-D widgets are "the OTHER
    // side of this boundary … NOT reached through `for_each`"), so the
    // widgets-manifest blanket-ban OVERSHOT that stated scope.
    //
    // The DURABLE D3 guard for the `for_each` path is not "the whole widgets
    // library may never depend on openapp-model" — it is "the `for_each`
    // SOURCE itself does not consume the Model channel". So we re-point arm (b)'s
    // second half onto `crates/openapp-widget/src/reactive.rs` (the `for_each`
    // module): comment-stripped, it must name NEITHER `openapp_model`/`ListModel`
    // NOR `Subscription`/`VecModel` in live code. (The complementary guard that
    // `VirtualList` does NOT reach `for_each` is the p5-3-14 B18-b boundary
    // witness.) AP#18: making `for_each` consume a `VecModel`/`Subscription`
    // re-REDs this; the first arm (the one named openapp-widget edge, above)
    // is the dependency-graph guard.
    let reactive_src = strip_rust_comments(&read_manifest_relative("src/reactive.rs"));
    let reactive_norm = reactive_src
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        !reactive_norm.contains("openapp_model")
            && !reactive_norm.contains("openapp-model")
            && !reactive_norm.contains("ListModel")
            && !reactive_norm.contains("VecModel")
            && !reactive_norm.contains("Subscription"),
        "B16(b) D3 (re-pointed at p5-3-14): crates/openapp-widget/src/reactive.rs (the \
         `for_each` module) must NOT name `openapp_model`/`ListModel`/`VecModel`/`Subscription` \
         in live (comment-stripped) code — `for_each` consumes `Signal<Vec<T>>`/iterator ONLY, \
         NEVER the Model channel. (The Phase-D `VirtualList` in `openapp-widgets` consumes the \
         Subscription channel on the OTHER side of this boundary, by design — its B18-b witness \
         pins that it does not reach `for_each`.)"
    );
}

/// Strip `//` line comments AND `/* */` block comments from Rust source before
/// matching, so a D3-boundary mention inside a `///` doc-comment cannot
/// false-RED the re-pointed arm (b).
fn strip_rust_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("readable src dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}
