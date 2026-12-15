# Mounted scene-widget layout benchmark

```sh
cargo run --release --locked --manifest-path benchmarks/framework/Cargo.toml --bin scene_layout
```

The harness mounts a `SceneView` containing 10, 100, 500 or 1,000 semantic nodes,
each with a native widget child through `with_widget_nodes`. Each node returns a
nonempty cloned semantic label. The child has an explicit intrinsic size; no
text shaping, painter, window, or GPU participates. It asserts the native row,
content wrapper and leaf widgets are mounted before measuring `Runtime::layout`.

Five initial layout passes settle mounting, followed by five warm-up calls per
case and seven batches of ten timed calls. Unchanged cases repeat the viewport;
resize cases alternate its width between 800 and 801 pixels. CSVs report median,
minimum and maximum microseconds per layout call. Setup and teardown are excluded.

## Comparison

Baseline production revision: `f44d59eb0e0c0687b6b5b55ab9365b66d8a49d46`.
After uses the scene lookup changes committed with this harness. Both binaries
used the same harness and lockfile, Rust 1.96 release `opt-level=3`, Linux x86_64,
AMD EPYC 9V74 (five exposed CPUs). Copy this harness into a worktree at the
baseline revision to reproduce before. Timing runs were sequential with no
concurrent builds/tests. Shared-cloud variation is visible in the raw CSVs.

| Nodes / layout | Before (ms) | After (ms) |
| --- | ---: | ---: |
| 100 / unchanged | 0.834 | 0.369 |
| 500 / unchanged | 13.972 | 1.862 |
| 1,000 / unchanged | 49.192 | 4.250 |
| 100 / resize | 4.725 | 4.429 |
| 500 / resize | 75.829 | 62.276 |
| 1,000 / resize | 280.506 | 217.859 |

Repeat medians at 1,000 nodes: unchanged **52.500 → 4.019 ms**, resize
**276.415 → 210.988 ms**. Raw summaries, including the small cases and batch
variation, were recorded at `280dbf57f1` under `results/scene-layout/` (not kept in
the tree). Small-case differences are noisy:
the first 10-node resize run is slower, while the repeat is faster. These are
CPU layout measurements, not whole-app frame-rate claims.

## Change and limits

The host previously searched the entire node list for each mounted row's ID.
It now builds one pass-local ID lookup while collecting the live z-ordered row
keys. The row order and node bounds still come from the current scene.

Each embedded widget's mapping, layout and activation also repeated a full-list
search. They now share a position hint. Every use validates the current node's
semantic ID at that position and returns the current node from the authoritative
list. A mismatch falls back to a fresh search. The hint never stores geometry or
a node value, so replacement under the same ID sees the new instance immediately.

Tradeoffs: one small shared hint per embedded widget, plus a transient host hash
map per structural placement. First lookup, reorder and removal can still need
linear fallback searches. No public API, widget identity, viewport transform or
ownership contract changed. Initial mounting is not benchmarked by these timings.

Resize remained a substantial bottleneck after the lookup savings. The
[structural solve scheduling follow-up](scene-layout-resize.md) profiles and
reduces that cost. The warmed semantic-read budget test bounds the optimized
lookups rather than asserting all runtime layout work is linear.

Validation includes a mounted layout semantic-read budget and native geometry
checks after reorder, same-ID replacement and removal. The geometry test also
asserts surviving native widgets are retained rather than rebuilt.
All 232 scene/layout tests passed (`cargo nextest run -p openapp-scene
-p openapp-layout --lib --test misc_1 --test misc_2`, with Linux test fonts).
Formatting and whitespace checks passed.
