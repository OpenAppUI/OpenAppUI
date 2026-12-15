# Effect delivery benchmark

Run the effect workload separately from the derived-only benchmark:

```sh
cargo run --release --locked --manifest-path benchmarks/reactive/Cargo.toml --bin effects
```

This uses the real signal runtime and retained `root_effect` handles. Each update
writes one source and flushes 1, 100, 1,000 or 5,000 effects. The effects read the
source directly, one shared derived value, or a shared chain of 16 derived values.
Effect call counts and final observed values are checked. No rendering is timed.

Baseline: `9e7c6bc03b476d9c492d37a6e05953d671f1f283` (already includes the indexed
unsubscribe optimization). Copy this harness into a worktree at that revision to
reproduce before. Both binaries use the same source/lockfile and Rust 1.96 release
settings. Linux x86_64, AMD EPYC 9V74, five exposed CPUs. Timing runs were sequential,
without concurrent builds or tests. CSVs recorded at `280dbf57f1` under `results/effects/` (not kept in the tree) contain seven
batch timings summarized as median/min/max microseconds per update after 20
warm-up updates; batch size is 200 updates for small lists, 20 for larger lists.

## Results

| Effects / input | Before (µs) | After (µs) |
| --- | ---: | ---: |
| 100 / source | 23.772 | 13.085 |
| 100 / shared 16-level chain | 28.641 | 26.422 |
| 1,000 / source | 1,116.910 | 197.308 |
| 1,000 / shared derived | 1,192.472 | 233.804 |
| 1,000 / shared 16-level chain | 1,165.950 | 371.241 |
| 5,000 / source | 23,018.803 | 913.698 |
| 5,000 / shared derived | 25,105.945 | 1,093.841 |
| 5,000 / shared 16-level chain | 23,905.646 | 1,941.846 |

Repeat medians for 5,000 effects: source 26.39 → 0.92 ms, one derived 25.30 →
1.05 ms, 16-level chain 24.17 → 1.77 ms. Shared-cloud noise is visible in the raw
batch ranges; these are not CI timing thresholds or whole-app FPS claims.

The earlier derived-only fan-out benchmark is retained as a control:
10,000 consumers measured 4.34 → 4.15 ms. No additional derived-only speedup is
claimed; the effect optimization preserves the prior gain.

## Change and limits

Before each effect, the old check scanned the entire computation arena for dirty
deriveds, then expanded their downstream consumers. Even when none were dirty,
N effects paid N arena scans.

Each signal now carries an optional producer key, the non-owning inverse of its
producing computation's existing output link. It is installed with the derived
computation and cleared when that computation is removed. The check walks the
current effect's recorded input ancestry and stops at a dirty derived. Ordinary
source-only effects skip traversal. The traversal is fresh for every effect:
there is no cross-callback cache or dirty-queue-length shortcut.

For graphs with at most 256 computations, a bounded clean-graph scan avoids the
cost of walking a deep, settled chain separately for each effect. The first 16
visited ancestor keys use stack storage; longer paths use a hash set. This keeps
cycles bounded without imposing a hash allocation on every short path. The first
unbounded upstream prototype regressed small/deep cases; it was not retained.

The tradeoff is an extra optional producer key per signal and traversal scratch
space when needed. Effects that share large/deep ancestry still inspect that
ancestry separately. Newly discovered dependencies mid-callback retain the same
next-round repair contract as before. No public API or ownership rule changed.

Validation: all 808 signal tests passed, including a reference comparison against
forward reachability across changing dependencies and mixed dirty sets, plus the
existing queue-shrink/regrow, cycles, nested-flush and panic-recovery regressions.
All 12 mounted editing/numeric-policy tests also passed with the native Skia
feature set. Formatting and whitespace checks passed.
