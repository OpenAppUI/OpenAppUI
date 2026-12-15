# Reactive fan-out benchmark

A lightweight release harness for one source signal feeding independently
memoized derived consumers. Each operation writes the source, flushes the actual
signal runtime, and reads every consumer. Values are checked after measurement.
Setup/teardown are outside timing; this is not a rendered-frame benchmark.

```sh
cargo run --release --locked --manifest-path benchmarks/reactive/Cargo.toml
```

The CSVs report microseconds per operation: median/min/max of seven batches,
following 20 warm-up updates. Batches contain 200 updates, or 20 at 10,000
consumers. This includes the vector/index transition boundary, not just large
fan-outs. Use a separate `CARGO_TARGET_DIR` when sharing a native test cache.

## Comparison

Baseline production revision: `929969cb390b3f01be5d008a75544080026680d9`.
The after binaries use the subscriber-storage change committed with this harness.
Both worktrees used the same harness, lockfile, Rust 1.96, and standalone release
profile (`opt-level=3`). To reproduce before, copy this benchmark directory into
a worktree at the baseline revision, preserving `../../crates` dependencies.

Linux x86_64, AMD EPYC 9V74, five exposed CPUs. Timing runs were sequential with
no concurrent builds/tests. These are shared-cloud measurements, not CI limits.
The repeat files come from the same two binaries, after/before/after/before.

| Consumers | Before (µs) | After (µs) |
| ---: | ---: | ---: |
| 1 | 0.545 | 0.522 |
| 32 | 10.676 | 9.852 |
| 100 | 30.947 | 29.046 |
| 256 | 98.008 | 82.111 |
| 257 | 102.868 | 107.115 |
| 512 | 267.176 | 195.225 |
| 1,000 | 663.625 | 380.724 |
| 10,000 | 45,077.610 | 3,992.246 |

The repeat 10,000-consumer run was 43,098.588 → 4,136.967 µs: about 10–11×
faster in both runs. Small cases are broadly comparable; this does not establish
a win at every size. The first run has a 4% cost at the 257-consumer transition;
the repeat is faster there. Raw results, including all intermediate sizes and
batch variation, were recorded at `280dbf57f1` under `results/` (not kept in the tree).

## Mechanism and tradeoffs

Previously, each computation unsubscribed with a full `Vec::retain` scan before
re-recording its dependencies. Re-running N consumers of one source therefore
scanned that source's N-entry list N times.

Up to 256 subscribers still use a compact vector. Larger lists use a boxed hash
index from the full generational computation key to an ordered slot. Removal
marks a slot empty; insertion appends. This preserves the existing traversal
order, including moving a re-subscribed edge to the end. At more than half empty
slots, compaction preserves order and rebuilds the index. Each such linear pass
is charged to the removals since the previous compaction, making removal
amortized constant time for large lists. It does not cache dependencies across
user-code execution or change scheduling, panic repair, or ownership rules.

Large lists spend extra memory on their index and empty slots. Slots compact as
the list shrinks, oversized buffers shrink, and lists demote at 128 live entries.
The lower demotion threshold avoids repeated promotion at the cutoff. Small
lists do not allocate a hash index.

Tests compare membership/order against a vector oracle through 20,000 changes,
check generational slot reuse, and exercise 512-consumer branch changes, effect
disposal, and panic recovery before a dependency is re-read. The complete signal
suite also covers scheduling, cycles, self-disposal, scopes and reentrancy.

Validation: `cargo nextest run -p openapp-signals --offline` passed all 807 tests.
The full suite also exposed documentation coverage gaps in the earlier editing
additions; their missing helper docs and source-file coverage entries are fixed
alongside this change.
All 12 mounted editing/numeric-policy tests also passed after the change, using
`with_linux_test_fonts.sh cargo nextest run -p openapp-widgets --test behav_50
--test misc_1 -E 'test(ergonomic_editing::) | test(ergonomics_policies::)'`.
Formatting and whitespace checks passed.

The subsequent effect-delivery optimization has its own pinned baseline and
results in [effects.md](effects.md). The measurements above remain the original
subscriber-storage comparison.
