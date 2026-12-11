# Mounted scene resize: structural solve scheduling

This continues the [mounted scene layout benchmark](scene-layout.md). Baseline
production revision: `8033323f7468753daddcde92e7074ce716abb8b3`. Both binaries use
the same `scene_layout` harness, lockfile and release settings. After uses
`6fd70a5f634a5c77e10326f25676459da2f309ed`. The earlier ID
lookup improvements are already present in this baseline.

Run ordinary timings without a trace subscriber:

```sh
cargo run --release --locked --manifest-path benchmarks/framework/Cargo.toml --bin scene_layout
```

For diagnosis, `--profile` installs a subscriber only after warm-up, and reports
span counts and inclusive times for one unchanged layout and one resize at
1,000 nodes. Those instrumented durations are not benchmark results; nested
spans overlap and tracing itself costs time.

```sh
cargo run --release --locked --manifest-path benchmarks/framework/Cargo.toml --bin scene_layout -- --profile
```

## Results

Linux x86_64, AMD EPYC 9V74 (five exposed CPUs), Rust 1.96, release
`opt-level=3`. Binaries ran sequentially with no concurrent local builds/tests.
Seven batches of ten layout calls per case; setup and warm-up are excluded.
All values below are median milliseconds per call.

| Nodes / case | Before | After | Repeat before | Repeat after |
| --- | ---: | ---: | ---: | ---: |
| 10 / unchanged | 0.044 | 0.042 | 0.050 | 0.047 |
| 10 / resize | 0.281 | 0.257 | 0.287 | 0.272 |
| 100 / unchanged | 0.370 | 0.816 | 0.377 | 0.371 |
| 100 / resize | 4.667 | 2.579 | 4.499 | 2.496 |
| 500 / unchanged | 2.085 | 2.109 | 2.760 | 1.857 |
| 500 / resize | 59.715 | 18.316 | 56.809 | 14.396 |
| 1000 / unchanged | 4.324 | 4.164 | 4.376 | 4.300 |
| 1000 / resize | 252.078 | 34.330 | 218.116 | 32.904 |

At 1,000 nodes, resize falls **252.1 → 34.3 ms**, with the repeat
**218.1 → 32.9 ms** (6.6–7.3× faster). This is still too expensive for a
16.7 ms full-frame budget, even before painting.

Unchanged layout remains roughly **4.2–4.3 ms**. The small measured reduction
is not a material solution to idle cost. The 100-node unchanged result in the
first run is especially noisy; its repeat is essentially unchanged. Shared-cloud
variation is visible in the raw minima/maxima. Do not interpret the mapping fast
path as a proven large end-to-end speedup.

Raw results (recorded at `280dbf57f1` under `results/scene-layout-resize/`, not kept in
the tree) include both pairs and a separate
instrumented profile. The unchanged profile reports six mapping publications,
two disabled-state walks, one focus-ring rebuild and 3,001 bounds commits.
Resize now spends substantial time in reconciliation and the remaining solves.
Inclusive trace timings overlap and are not added together.

## Changes

Structural placement used to solve the whole window after almost every
container: 2,002 solver calls in the 1,000-node fixture. Placement now visits
containers by tree depth, preserving declaration order within a depth. Child
changes inside a fixed-size absolute container can be batched because they do
not affect sibling allocation. The solver runs before the next depth reads its
parent's placement. Unpinned containers or changes to the container's own style
force an immediate solve. The existing bounded geometry convergence remains.
This fixture now requires four solver calls.

Identical child placements and own-size pins no longer dirty the solver.
Transparent-wrapper propagation still runs even when the wrapper itself did not
change. The original intrinsic-size bookkeeping remains in place.

The recursive solver's stack allowance is computed once for the window solve,
rather than scanning the full tree before each placement re-solve. Topology is
fixed within this transaction; the next reconcile/reveal solve computes a new
allowance. Measurement probes still compute their own allowance.

An embedded scene widget's mapping reads its live transform once. Identity
transforms bypass AABB inversion/corner mapping: conjugating identity by a
translation is still identity. Nonidentity transforms use the sampled transform
consistently. No geometry is cached across publications, and reactive transform
reads still occur every time.

## Scope and remaining costs

The harness measures CPU `Runtime::layout` calls on a mounted scene with native
widget children, without painting, GPU work or text shaping. It does not measure
first mount or full-frame latency. These calls retain the runtime's state,
focus, mapping and geometry publication contracts. Dynamic mappings still run
at each publication boundary, including reads backed by interior mutability.

Resize still has reconciliation and measurement costs after reducing repeated
solves. Unchanged layout still walks state and focus, republishes bounds, and
publishes mappings at multiple preparation boundaries. Neither case should be
interpreted as a completed frame-budget optimization.

The regression fixture bounds solver calls independently of wall-clock timing
and checks all committed child rectangles after resize, including offscreen
children. Existing tests cover reorder/replacement/removal and native geometry;
broader validation covers nested structural containers, transparent wrappers,
content sizing, and warm/cold layout equivalence.

## Validation

The integrated run selected the scene/layout libraries and miscellaneous tests,
core widget library/boundary/warm-cold tests, and widget structural, transparent,
editing and invariant targets: **2,235 passed, six failed, one skipped**.
All six failures also reproduce on the unchanged upstream baseline:

- `ergonomics_card_d_sizable::sizable_points_at_layout_sizing_cookbook`:
  missing documentation pointer.
- `conf_u4_dispatch::capture_override_roster_is_explicit`: stale capture roster.
- `behav_badged_widget_arena_severance::badged_widget_control_bare_tree_registers_drop_target`:
  drag acceptance assertion.
- Three `apinw_nw10_reorderable_drop_gate` tests: pointer presentation convergence.

The first two baseline checks ran their original source-only test modules in a
small standalone harness against the baseline source tree. The four drag checks
ran through native nextest at the baseline revision. These are not optimization
regressions, but the selected suite is not entirely green.

The skipped `behav_w609_binding_roster` census failed in the earlier broader run:
missing Announcement/PrintPreview fixtures and a stale TreeGrid fixture. Its
entire widget source/fixture directory is byte-identical to the upstream
baseline; the census inputs did not change in this optimization.

Before integration with the newer PR commits, the focused runs passed all 232
scene/layout tests, all 674 selected core widget tests, and 370 of 371 selected
widget tests (the census failure above). Formatting and whitespace checks pass.

The [ID lookup and reconciliation follow-up](scene-layout-lookups.md) continues
this work, including the unchanged-layout overhead.
