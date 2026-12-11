# Windows example resources

All 29 example binaries include the shared `build.rs`. It emits linker arguments
only for that package's binary, leaving library/test consumers unchanged. The
release subsystem flags already exist. `status-item` is the source directory for
the Cargo package/binary `status-item-example`; resources use the package name.

On a Windows MSVC host, an unavailable or failing `rc.exe` fails the build.
Activate the Windows SDK developer environment or set `OPENAPP_RC` to its
resource compiler executable. No Windows SDK installation or registry change is
performed by this helper. It emits `OUT_DIR/openapp.rc` and `openapp.res`, then
links the resource and uses `/MANIFEST:NO` to prevent automatic replacement of
the embedded manifest. Non-Windows native targets return before invoking RC.

Non-Windows hosts targeting Windows require the explicit
`OPENAPP_WINDOWS_CHECK_ONLY=1` marker, exported by the existing guarded
`scripts/win_cross_check.sh`. That script allows only check/clippy and refuses
linking subcommands. This path does not produce a packaged executable. A real
Windows host always invokes RC, even if that marker is present.

The application manifest renders a package-specific SxS assemblyIdentity and
four-part Cargo version. This SxS identity does not set a Shell AUMID.
The application manifest declares PerMonitorV2, the older true/pm DPI fallback,
longPathAware, and asInvoker with uiAccess false. These declarations do not
change system policy; long-path support also depends on the host OS policy.
VERSIONINFO takes fixed numeric components and string versions from the binary
package's Cargo version. The resource uses US-English/Unicode string metadata.
No timestamp or task-machine paths are embedded into those resources.

`openapp.ico` mechanically represents the existing
`packaging/linux/openapp.svg` at 16, 24, 32, 48, 64, 128, and 256 pixels.
`icon-provenance.json` binds the original SVG and individual PNG representations.
No icon design or vector-symbol replacement is included.

## Applied resources and consumer identities

The definition manifest now has a required first `assemblyIdentity`, rendered
as `OpenApp.Examples.<actual Cargo package>` with a four-part numeric Cargo
version. Its optional processorArchitecture attribute is omitted: the SDK
rejected the earlier wildcard definition identity. Those failed SDK runs and
the earlier missing-identity failure remain historical evidence.

Windows-only consumer edits supply 24 GUI startup `WindowConfig.app_id` values
matching installer metadata. Hello overrides `com.openapp.HelloWindow` only on
Windows; its non-Windows identity remains unchanged. Two app-world witnesses
set only headless thread-local WidgetApp IDs. Todo retains `com.openapp.todo`.
`disk-treemap` has an unsupported-Windows notice path and receives no dead
runtime identity call. `status-item-example` runs on Windows like every other
host, under its own cross-platform app id (`com.openapp.Counter`), which is
also its proposed installer AUMID, as Todo's `com.openapp.todo` is. Todo
retains `com.openapp.todo`; its test-facing `build_app` ID alone did not cover
the separately constructed production `run` path. The metadata records source
assignment for 26 GUI startup routes, two headless thread-local-only routes and
one unsupported Windows route; it does not claim 29 native runtime bindings. SxS identities remain separate from Shell AUMIDs, including
Todo's `OpenApp.Examples.todo` manifest versus `com.openapp.todo` consumer ID.

## Recorded artifact evidence and epoch

Root's `outputs/windows-resource-validation/ordinary-debug-pe/receipt.json`
records three ordinary Cargo dev binaries: build exit 0, PE resource inspection
exit 0 and SDK manifest extraction/validation exit 0 for each. The artifact
scope excludes libtest/test-support and records zero binary launches. These
are console-subsystem dev PEs, not accepted release packages.

| Dev binary | Actual embedded SxS identity | Version | Recorded PE SHA256 |
|---|---|---|---|
| `hello-window` | `OpenApp.Examples.hello-window` | `0.2.0.0` | `58854f68be5de8f122e372a1a70be0630e0655a18a42cdd40fecc3e3f743dccb` |
| `widget-showcase` | `OpenApp.Examples.widget-showcase` | `0.2.0.0` | `8570da47a2e549bf30057ba99d30295c3559827dc0a68dfabbaa54633ea348a3` |
| `text-playground` | `OpenApp.Examples.text-playground` | `0.2.0.0` | `ee5472062460f1023912cc96e287a12cb19874eaf9fbba12ccf9fcc463b5735f` |

This receipt belongs to the earlier resource build before the subsequent toast,
session, and consumer-identity changes. Its recorded hashes and manifests are
preserved; paths under the shared native-target cache are mutable and do not
prove that the current source or a later cache binary was tested. No current
runtime AUMID/notification/shortcut acceptance is inferred. Release builds,
all-29 binary resource acceptance, MSI compilation, installation and signing
remain separate from this three-demo dev PE evidence.

The applied 26-file source delta is recorded separately in Root's
`outputs/windows-consumer-identities-validation/application.json` and explicitly
reports zero compiler/native calls. Framework toast/bootstrap changes need
their own current-epoch checks.

After an ordinary build, inspect the artifact without executing it:

```powershell
python scripts/inspect_windows_resources.py target/debug/hello-window.exe --package hello-window --version 0.2.5 --subsystem 3 --debug-info false
python scripts/inspect_windows_resources.py target/release/hello-window.exe --package hello-window --version 0.2.5 --subsystem 2 --debug-info false
```

Pass `--debug-info true` only when the actual Cargo profile emits debug symbols
(the build script Cargo `DEBUG` input). Pass false otherwise; subsystem follows
debug_assertions independently. Repeat for showcase and text. The verifier reads actual PE resource directories,
manifest XML namespaces and values, fixed/string version fields, and each icon
payload. Incorrect subsystem, missing/duplicate resources, wrong policy/version,
and icon size/payload mismatches fail validation. Debug binaries keep a console;
release binaries use the already-landed Windows subsystem attribute.

For an independent SDK manifest check, extract RT_MANIFEST/1 with `mt.exe` to a
temporary task file, then run `mt.exe -manifest <file> -validate_manifest`.
The compiler-slot acceptance run must also pin RC inputs/outputs and actual
linked PE bytes, and preserve the current missing-resource RED baseline.

R10 preparation uses installer ownership. `identities.json` supplies deterministic
per-package proposals, preserving the explicit `com.openapp.todo` application ID.
The Windows GUI startup IDs are now aligned at source level; actual runtime
identity, installed shortcut properties and toast delivery still need their
separate acceptance. Headless and unsupported rows are not native proof. The installer must create
a matching Start-menu shortcut using Shell property APIs, preserve a stable AUMID
across upgrades, and remove only its own shortcut on uninstall. Neither resource
embedding nor this metadata performs any of those actions. Resource embedding and this metadata remain inert. The framework separately
implements the process AUMID setter in `windows/aumid.rs`; `run_app` and
`run_app_pumped` prepare the supplied initial-window identity before native
bootstrap. `runtime_AUMID_assignment_implemented` means that source route exists,
not that a live getter, installed shortcut or toast has been accepted. Headless
app-world witnesses set only their thread-local WidgetApp ID and never enter
that native bootstrap; unsupported examples retain false assignment flags.
`shortcut_creation_implemented` describes runtime create-if-missing (false by
design); Python installer authoring separately emits the matching shortcut
property. Native query/shortcut/toast acceptance is explicitly UNRUN. No
certificate acquisition or user/global policy write occurs in these helpers.
