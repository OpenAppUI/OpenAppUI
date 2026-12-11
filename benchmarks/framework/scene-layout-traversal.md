# Mounted scene layout: allocation and traversal follow-up

Baseline production sources: `5eeec801661a6bc20871fed12f0b217719a6a537`.
This continues [ID lookup and reconciliation work](scene-layout-lookups.md),
using the same unchanged `scene_layout` fixture and release build settings.
Measurements cover CPU layout only, without painting, text shaping or GPU work.

## Changes

A clean root compares its live layout revisions directly with the snapshot
saved after its last solve. The private revision snapshot uses the same
integer-key hasher as the arena's existing widget-ID maps. It no longer builds a temporary hash map just for
equality. Changed solve inputs skip that comparison entirely. Missing records
and snapshot membership still participate in equality; invalidation and reveal
debt retain their existing gates.

Focus collection uses a traversal stack instead of cloning a child vector at
every node. Reversed stack insertion preserves document-order traversal.
Roving groups, visibility, dynamic mappings and focusability still follow the
existing live checks.

New opt-in trace spans distinguish theme, font, prescan, contribution, wiring
and content-floor work. Timing runs have no trace subscriber.

## Measurements

Linux x86_64, AMD EPYC 9V74, five exposed CPUs, Rust 1.96, release
`opt-level=3`. Same fixture and seven batches of ten calls as the previous
stage. Runs were sequential, after all local compilation and tests finished.
Values are median milliseconds per layout call.

| Nodes / case | Before | After | Repeat before | Repeat after |
| --- | ---: | ---: | ---: | ---: |
| 10 / unchanged | 0.031 | 0.030 | 0.031 | 0.028 |
| 10 / resize | 0.249 | 0.224 | 0.250 | 0.226 |
| 100 / unchanged | 0.241 | 0.217 | 0.264 | 0.229 |
| 100 / resize | 2.151 | 1.967 | 1.888 | 2.046 |
| 500 / unchanged | 4.234 | 1.131 | 1.225 | 1.186 |
| 500 / resize | 11.405 | 10.825 | 10.717 | 10.897 |
| 1000 / unchanged | 2.730 | 2.625 | 2.728 | 2.599 |
| 1000 / resize | 25.176 | 25.587 | 25.197 | 23.378 |

At 1,000 nodes the unchanged case improves 4–5% in both pairs. Resize does
not show a reliable gain: the first pair is slightly slower and the repeat
faster. This remains above a 16.7 ms full-frame budget before painting.
Raw CSVs and diagnostic profile (recorded at `280dbf57f1` under
`results/scene-layout-traversal/`, not kept in the tree) retain batch
minima/maxima; shared-cloud timing noise remains visible. Profile spans are
inclusive, overlap and add instrumentation overhead.

An inherited-style clone experiment was tested and removed before these final
measurements because the measured resize results did not justify retaining it.
The final code does not change style cascading.

## Validation

All 1,276 selected native tests pass on the final code: 674 core widget tests,
232 scene/layout tests and 370 widget behavior tests. The same pre-existing
binding-roster census test is excluded (one skip). Coverage includes root
invalidation/reveal, focus traversal and roving groups, dynamic mapping,
hidden trees and mounted resize geometry. Tests used nextest process isolation
and the Linux font wrapper. Formatting and whitespace checks pass.
