# Framework CPU benchmarks

This standalone release harness exercises real framework entry points without
Skia, a window, or a GPU. It complements the editing-specific benchmarks.

```sh
cargo run --release --locked --manifest-path benchmarks/framework/Cargo.toml
# Optional case-name substring:
cargo run --release --locked --manifest-path benchmarks/framework/Cargo.toml -- scene
```

Use a separate `CARGO_TARGET_DIR` if sharing the workspace's native test cache.
The cloud validation environment also requires sourcing its `env.sh`.

Each CSV row reports microseconds per operation: median/min/max of seven batches,
after 20 warm-up operations. Setup is outside the timer. Each reactive operation
writes the shared source, flushes, and reads every derived consumer; pane layout
solves all panes; text measurement builds and solves its single-leaf Taffy tree
with a cheap synthetic measurement callback (no text shaping); scene queries sort
and hit-test overlapping rectangular nodes through `hit_test_scene_object`.
Scene IDs are unique, hit/miss outcomes are checked outside timing, and bounds,
z-index and inputs cross `black_box` to retain the intended work. Sorted,
five-layer, and deterministically shuffled z-orders cover different sort paths.

## Recorded comparison

`before.csv` (recorded at `280dbf57f1` under `results/`, not kept in the tree) uses production sources at
`465b4b93d08e22759efeb045ce20bbb403367c41`; `after.csv` uses the changes committed
with this harness. The same harness and lockfile were used on both revisions.
To reproduce the baseline, copy this standalone benchmark directory into a
worktree at that revision, preserving the relative `../../crates` dependencies.

Environment: Linux x86_64, AMD EPYC 9V74 (five exposed CPUs), Rust 1.96,
`opt-level=3`, default standalone release settings, no concurrent builds during
timing. Repeated scene and text-measure runs use the saved before/after binaries
on the same machine. These are shared-cloud timings, not CI thresholds.

Median microseconds per operation from the full runs:

| Case | Before | After | Reduction |
| --- | ---: | ---: | ---: |
| 10,000-node sorted hit | 62.128 | 52.343 | 15.7% |
| 10,000-node five-layer hit | 215.254 | 96.121 | 55.3% |
| 10,000-node shuffled hit | 532.026 | 211.133 | 60.3% |
| Single-leaf text measurement | 0.315 | 0.276 | 12.4% |

The repeat run confirms the scene reductions (roughly 12–66%, depending on
pattern). The tiny text-measure result is noisier: the repeat was 0.364 → 0.285 µs.
All raw cases, including misses, smaller scenes, and unchanged controls, were
recorded at `280dbf57f1` under `results/`; rerun the harness to regenerate them.

The scene change samples every live z-index once into a `(z, index)` permutation
and stable-sorts by z. It refreshes on every call, so interior z changes remain
visible and equal keys preserve declaration order. The permutation uses more
memory (16 rather than 8 bytes per entry on this target). An evaluated
`sort_by_cached_key` alternative improved shuffled scenes but slowed small sorted
scenes and did little for five-layer scenes; it was not retained.

The text-measure change reserves one Taffy node instead of the default sixteen;
the tree always contains exactly one leaf. It does not bypass layout, reuse
callbacks, or introduce a cache.

No reactive or pane implementation changed in this comparison. In particular,
the 10,000-consumer fan-out case remains a roughly 50 ms stress case. Inspection
found that `run_computation` removes each consumer with a linear `retain` on its
source's subscriber list, giving this fixture quadratic unsubscribe work. That
is a follow-up candidate requiring dependency-change, panic-repair, disposal,
and execution-order validation before replacing subscriber storage.

These measurements do not establish frame-rate, GPU, text-shaping, or whole-app
latency improvements. Native scene tests separately exercise paint ordering,
culling, transforms, live z updates, and the one-z-read-per-node work budget.

Native correctness/work-budget validation (with the platform's Skia dependencies
and test fonts installed):

```sh
scripts/with_linux_test_fonts.sh cargo nextest run \
  -p openapp-scene -p openapp-layout --lib --test misc_1 --test misc_2
```

Validation for this change: all 230 tests across these six binaries passed.
The old source-spelling z-sort guard was replaced with an actual overlapping-node
hit-test assertion; the 1,000-node paint/hit work tests now require one z-key read
per node. Formatting and whitespace checks passed.

The subsequently implemented subscriber-storage optimization and its own pinned
comparison are documented in `../reactive/README.md`; the CSVs above retain the
original scene/layout comparison.

Mounted scenes with native widget content are benchmarked separately in
[scene-layout.md](scene-layout.md), with a later production baseline and both
unchanged and viewport-resize workloads.

The [structural solve scheduling follow-up](scene-layout-resize.md) profiles
mounted scene resizing and documents the next comparison.

The [ID lookup and reconciliation follow-up](scene-layout-lookups.md) measures
the next reduction in unchanged-layout and resize costs.

The [allocation and traversal follow-up](scene-layout-traversal.md) measures
direct revision comparison and focus traversal allocation removal.
