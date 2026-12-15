# DevTools PNG goldens

The root and pane goldens pin the Graphite inspector introduced by du-02
and du-03. Inspector chrome deliberately uses its own palette under both
light and dark host themes. The paired host-theme fixtures remain useful:
they catch accidental theme leakage, rather than require different chrome.

`p4_27a_devtools_root_{light,dark}_theme.png` cover the root shell. The
`p4_*` pane sets cover their named idle, interaction and populated states.
Companion contrast assertions keep the WCAG AA floor at 4.5:1.

A devtools golden never pins ids, lines or timestamps; the ingest seam
canonicalises them under test. A data-bearing golden renders a known record
list (`push_record_for_test`) on the fixture ring
(`set_fixture_ring_for_test`), never the live ring — witnessed by
`tests/misc/behav_w568_canonical_records_render_identically.rs`, where the
same list with every id, line, file and timestamp offset paints the same
pixels.

The `du/` workspace goldens keep their single `MAIN` window: their populated
states inspect the inspector itself through the bridge (AX tree, frame
reports, faults, recorder). The ring is the one self-observation channel a
golden must not pin, so it is cut — plain workspaces render an EMPTY fixture
ring (chrome), populated states the checked-in `p4_9_1_scene`. A painted date
or name reads `openapp_platform::clock::system_now`, which the headless
harness pins.

Regenerate only the affected test family, then inspect every changed PNG:

```sh
UPDATE_GOLDENS=1 cargo nextest run -p openapp-devtools \
  --features devtools,widget-body --test seam \
  -E 'test(seam_d9_devtools_root_png_goldens::)'
```

The root consumer is
`crates/openapp-devtools/tests/seam/seam_d9_devtools_root_png_goldens.rs`.
The fixed-palette structural companion is in the same family's
`seam_d9_devtools_root_theme_cascade.rs`. Whole-window comparisons retain
`GoldenMode::PerPixelMae { threshold: 0.01 }`.

The dr-05 visual review and exact changed-image inventory are recorded in
`docs/build/devtools-retire/RESULTS-dr-05.md`.

## du-08 — DevTools-upgrade workspace goldens (`du/`)

`du/*.png` pin the refreshed Graphite chrome per rail workspace. Each is
the LIVE-rendered `DevToolsRoot` framebuffer (mounted through `WidgetApp`
+ `HeadlessHarness`, the production runtime path), compared with
`GoldenMode::PerPixelMae { threshold: 0.01 }`:

- `du/{performance,signals,input,environment,accessibility}_1000x650.png`
  and `_600x400.png` — every workspace at both sizes (the 600×400 set
  shows the icon-only 52px rail + the vertical pane stack).
- `du/performance_frames_expanded_1000x650.png` — the Performance
  `[Frames]` view with the top frame row expanded into its detail band
  (the injected 4/13/25 ms records exercise the normal/WARN/DANGER `ms`
  tokens).
- `du/accessibility_selection_1000x650.png` — the AX tree with a node
  selected + the node inspector's role/name/bounds/actions.
- `du/input_recording_1000x650.png` — the Input workspace with Record
  armed (REC dot + toggle on + trace filename).
- `du/environment_armed_1000x650.png` — the Environment workspace with a
  fault ARMED (added in du-11): the `FaultPane`'s WARN amber ARMED banner
  + a DANGER dot on the armed knob + du-03's status-bar `! armed` chip.

> du-11 re-blessed every `du/*.png` to the post-du-09 (Fault pane) +
> post-du-10 (pane polish + overflow) chrome and added the ARMED variant
> above. The `du-08` blockquote that once marked the ARMED golden absent
> is superseded — the Fault pane (du-09) makes the armed state reachable.

### Regeneration

```sh
UPDATE_GOLDENS=1 cargo nextest run -p openapp-devtools \
  --features devtools,widget-body \
  --test seam -E 'test(seam_du10_workspace_goldens::)'
```

After regenerating, LOOK at each PNG (and its companion dump under
`OPENAPP_DUMP_DIR/devtools/du-08/`), review `git diff -- .../tests/goldens/du/`,
and name the visual change in the commit message.

### Test consumer

`crates/openapp-devtools/tests/seam/seam_du10_workspace_goldens.rs`
(the `du-08` witness) blesses/compares these AND measures WCAG-AA
contrast on the rendered rail-label + pane-header zones from the same
framebuffer. The random-walk stress smoke is
`crates/openapp-devtools/tests/behav/behav_du08_workspace_random_walk_smoke.rs`.

> HISTORICAL (superseded by du-11): the `Environment-with-ARMED-banner`
> golden was once intentionally ABSENT because the Fault pane shipped as a
> placeholder (its fault-injection / ARMED state was deferred). du-09
> shipped the pane + the live fault seams and du-11 blessed
> `du/environment_armed_1000x650.png`, so the armed banner is now pinned.
