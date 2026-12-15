# Mounted scene layout: ID lookups and reconciliation scans

This continues the [structural solve scheduling work](scene-layout-resize.md).
Baseline production sources: `4c5bc247ea66929e64c97b73d291b50e6dae8a81`.
After production sources: `10cbf265da96dd8acb77295f6784daefd76f10a7`.
The mounted `scene_layout` fixture and timing procedure are unchanged: 10, 100,
500 and 1,000 scene nodes with native widget children; seven batches of ten
layout calls after warm-up; no painting, text shaping or GPU work.

```sh
cargo run --release --locked --manifest-path benchmarks/framework/Cargo.toml --bin scene_layout
```

## Results

Linux x86_64, AMD EPYC 9V74 (five exposed CPUs), Rust 1.96, release
`opt-level=3`. Timing runs were sequential with no concurrent local builds or
tests. Values are median milliseconds per `Runtime::layout` call.

| Nodes / case | Before | After | Repeat before | Repeat after |
| --- | ---: | ---: | ---: | ---: |
| 10 / unchanged | 0.043 | 0.031 | 0.045 | 0.035 |
| 10 / resize | 0.258 | 0.234 | 0.257 | 0.209 |
| 100 / unchanged | 0.343 | 0.237 | 0.367 | 0.250 |
| 100 / resize | 4.484 | 1.990 | 2.406 | 2.029 |
| 500 / unchanged | 1.814 | 1.263 | 1.970 | 1.267 |
| 500 / resize | 13.549 | 10.346 | 13.718 | 10.971 |
| 1000 / unchanged | 3.818 | 2.579 | 3.904 | 2.844 |
| 1000 / resize | 37.949 | 26.392 | 34.301 | 24.675 |

At 1,000 nodes, unchanged layout improves **3.82 → 2.58 ms**, with the repeat
**3.90 → 2.84 ms** (27–32% lower). Resize improves **37.95 → 26.39 ms**, with
the repeat **34.30 → 24.67 ms** (28–30% lower). These are separate paired
comparisons against the previous optimization stage, not cumulative multipliers.

Raw results (recorded at `280dbf57f1` under `results/scene-layout-lookups/`, not kept
in the tree) include both pairs and a diagnostic
profile. Shared-cloud noise is visible in the batch minima/maxima, particularly
the first 100-node resize baseline. The profiler is separate from timing runs:
its inclusive spans overlap and instrumentation adds overhead.

The unchanged profile still shows six mapping publications, two disabled-state
walks, one focus-ring rebuild and 3,001 bounds commits. Resize still has four
solver calls and substantial reconciliation/measurement work. The change reduces
lookup and scan costs while retaining those operations. Resize remains above a
16.7 ms full-frame budget before painting; this is not a frame-rate claim.

## Changes

Frequently read internal maps keyed by `WidgetId` now use `rustc-hash`'s integer
hasher. This covers the arena's slot lookup, pseudo-state, dirty and parent maps;
mapping visibility and declaration lookup; committed bounds and publication
membership; and shadow-node, sizing and placement-extent lookup. The alias fixes
the key type to `WidgetId`, whose ordinary values are allocated by the framework.
Public map signatures and user-keyed collections retain their existing types.
Membership, teardown and generational-slot validation still use the same code.

This adds a direct dependency pinned to the workspace's existing `rustc-hash`
2.1.2. The standalone harness previously resolved its indirect dependency to
2.1.3; its lockfile now resolves 2.1.2 too. Internal unordered-map iteration order
can change. Structural child order and placement order still come from the same
ordered topology and placement lists.

Reconciliation used to remove each visited widget's old records by scanning
three persistent lists once per visited widget. A 1,000-node scene has 3,001
widgets and 2,001 structural containers, making that retention quadratic.
It now collects the visited owners actually present in the walked topology,
filters the old lists once, and appends refreshed records in topology order.
Unvisited entries keep their order and values; visited entries retain their
previous final ordering. Hidden interiors outside the walk stay warm.

No cross-frame geometry or callback result cache was introduced. Dynamic
mapping publications, focus eligibility and disabled-source reads still run.
The previous depth-based solver scheduling remains in place.

## Regression coverage

The mounted scene test now also checks a linear retained-entry scan budget via
an opt-in trace event. It still checks the solver-call budget and every committed
child rectangle, including offscreen nodes. Existing tests exercise arena
identity/slot reuse, lifecycle teardown, bounds publication, mapping visibility,
selective reconciliation, hidden/revealed trees, nested sizing, and editing.

Validation passed **1,276 selected native tests**:

- 674 core widget tests: library, `behav_7`, `inv_3`, and `memo`.
- 232 scene/layout tests: libraries, `misc_1`, and `misc_2`.
- 370 widget tests: `behav_22`, `behav_34`, `inv`, `redx_2`, `behav_50`, and
  `misc_1`; the previously identified `behav_w609_binding_roster` fixture-census
  failure was excluded (one skip).

Linux tests used `scripts/with_linux_test_fonts.sh` and nextest process isolation.
The core geometry test helper was updated for the private map type. Formatting
and whitespace checks pass. The broader baseline failures documented in the
[previous stage](scene-layout-resize.md) remain outside this change.
