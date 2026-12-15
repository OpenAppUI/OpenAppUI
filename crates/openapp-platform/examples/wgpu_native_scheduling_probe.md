# Native scheduling acceptance probe

Run from an unlocked graphical macOS desktop on the main thread:

```sh
cargo build -p openapp-platform --example wgpu_native_scheduling_probe --features 'wgpu-compositor,__test-support,openapp-paint/__compositor-test-support'
MTL_DEBUG_LAYER=1 MTL_SHADER_VALIDATION=1 scripts/test_runner.sh $REPO/target/debug/examples/wgpu_native_scheduling_probe
```

Cargo discovers the example automatically; no manifest registration is needed.
On an unlocked Windows desktop, use:

```powershell
$env:VK_INSTANCE_LAYERS = 'VK_LAYER_KHRONOS_validation'
$env:VK_LAYER_VALIDATE_SYNC = '1'
cargo run -p openapp-platform --example wgpu_native_scheduling_probe --features gpu-vulkan,__test-support --locked
```

For CI, add the commands above to a graphical Mac lane, serializing native
window probes so unrelated windows do not occlude the two test windows. A
sandbox that denies Metal must run the binary natively, rather than skip it.
Keep the desktop unlocked and avoid manipulating the probe windows during its
roughly ten-second run. Assertions fail on unavailable Metal/software fallback,
missing progress, or exhaustion of the event-pump budget.

The probe uses `run_app_pumped` and the production platform handler. It never
calls `poll_frame` itself. The suspended-exposure case posts native redraws to
exercise acquisition failure while UI and viewport producers are clean. Recovery
must come from the production scheduler. Its
`App` implements ordinary dirty UI painting alongside retained GPU viewports.
Two actual AppKit or Win32 windows prove shared-device identity and independent progress.
Completed compositor present counters, UI recordings, and actual renderer calls
are checked independently. The test-only post-present callback observes the
production compositor and triggers its existing surface recreation injection.

Coverage:

- UI mutations in both windows during animation, with bounded present and event
  loop counts.
- Pause transitions, quiet 500 ms intervals, UI mutation while paused, and a
  clean sibling that stays idle.
- Explicit paused viewport requests and two further requests made *inside*
  renderer callbacks, without UI rerecording; a subsequent quiet interval.
- Native hide/show and minimize/restore, after a settling interval: hidden
  window idle, visible sibling advancing, restored window advancing again.
- A clean exposure with one injected suspended acquisition must retry and present
  without UI recording or viewport rendering; its sibling remains idle.
- Real native surface reconstruction after injected invalidation, successful
  subsequent presents, then both windows returning to quiet idle.

Readback checkpoints check the composed viewport and UI color whenever the UI
recording changes. Counters witness submission/presentation through the real
native compositor; they do not measure display scanout. The UI fixture is a
custom platform `App`, not the higher-level `WidgetApp` signal runtime. Display
sleep, hardware device loss, and physical monitor transitions are separate
coverage. The surface invalidation is injected; recovery itself is real.

## Recorded validation (2026-10-26)

Windows, NVIDIA RTX 2000 Ada / driver 572.16, Khronos and synchronization
validation: all phases and pixel checkpoints passed, exit 0, zero logged errors.
Final counters were `(246, 4, 242)` and `(356, 2, 354)`; both remained unchanged
through the final idle interval. A Windows negative control with `VK_DRIVER_FILES`
set to a nonexistent driver manifest failed as intended (exit 101): software
fallback produced no compositor presents and failed the acceptance assertion.
The following Metal record predates the added
pixel checkpoints; those additions have not been rerun on macOS here.

Apple M4, native Metal, `MTL_DEBUG_LAYER=1 MTL_SHADER_VALIDATION=1`:
all phases passed, exit 0. The runtime printed both “Metal API Validation
Enabled” and “Metal GPU Validation Enabled”; no validation errors were reported.
Final counters `(presents, UI recordings, viewport renders)` were `(225, 3, 224)`
and `(301, 2, 301)`. Both tuples remained exactly unchanged throughout the
final 500 ms idle interval. The paused explicit request produced one render and
one present; the request issued from rendering twice more produced three renders.
The hidden and minimized first window stayed unchanged while the second advanced.
After injected surface recreation the first window advanced by 27 presents.

Negative control:

```sh
OPENAPP_RENDERER=legacy scripts/test_runner.sh $REPO/target/debug/examples/wgpu_native_scheduling_probe
```

Failed as intended with exit 101 at the initial Metal-present assertion; both
observed compositor present counts stayed zero. This prevents a legacy/software
fallback from turning native wgpu coverage into a false pass.

Additional static checks:

```sh
cargo clippy -p openapp-platform --example wgpu_native_scheduling_probe --features 'wgpu-compositor,__test-support,openapp-paint/__compositor-test-support' -- -D warnings
rustfmt --edition 2021 --check crates/openapp-platform/examples/wgpu_native_scheduling_probe.rs
git diff --check
```
