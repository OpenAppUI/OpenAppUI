# Unsigned packaging and installer authoring

`scripts/package_windows.py` validates a pinned ordinary schema-3 build receipt
and the actual release PE manifest/version/original icon resources before any
output write. It creates a new directory with the EXE, Apache-2.0 license, package
manifest, and reproducible unsigned ZIP. Existing outputs are never replaced.
The package manifest retains the tested source commit and binary/receipt hashes.
Validation reads the same immutable payload snapshot that is staged. All icon,
license, and metadata bytes are captured before output creation; the shortcut
icon must match the original artwork provenance. `stage-review.json` binds every
payload, the WXS, icon, and package manifest by hash and size. Review that result
and supply its SHA256 to the installer compiler as `-StageReceiptSha256`.

To generate installer source, add `--installer-source --runtime-app-id <id>`.
The supplied ID must exactly match `packaging/windows/identities.json`. This
confirmation records the required runtime/notifier ID; it does not prove that
the app currently binds that ID. The toast/bootstrap card supplies that runtime
implementation. Installer AUMIDs remain separate from SxS manifest identities.

The generated WiX v4 source describes a per-user installation under
LocalAppData/OpenApp/Examples/<package>, and a package-specific Start-menu
folder. WiX's ShortcutProperty sets System.AppUserModel.ID on the shortcut.
Upgrade/component IDs are stable per package. Uninstall removes its own files,
shortcut, empty package menu folder, and application-specific HKCU bookkeeping.
No custom action, runtime shortcut repair, auto-start, or system policy write is
included. Generating source and compiling MSI perform no installation.
Upgrade ownership stays stable across architecture; component GUIDs differ for
x86, x64, and arm64 variants. The installed payload includes the Apache-2.0
license (`LICENSE.txt`).

`build_windows_installer.ps1` requires an already-installed WiX command-line
tool and an explicit architecture. It compiles the reviewed source without
running the MSI. WiX compilation and install/uninstall remain separate
acceptance steps; this proposal has not run them. Runtime DLL/prerequisite
inventory and clean-target launch acceptance are required before distribution;
the builder does not download or install prerequisites.
The reviewed acquisition route pins WiX 7.0.0. The wrapper's configured-major
policy accepts only `-WixMajorVersion 7` and requires `-AcceptWix7Eula` before
any tool invocation, including a potential version probe. Without that explicit
switch it refuses without invoking WiX. The wrapper itself does not probe the
version; Root's authorized acquisition record must bind the actual tool version
and hash before use. With acceptance it forwards exactly `-acceptEula wix7` on
the build command. It never invokes persistent `wix eula accept`, edits a user
profile, or treats unsigned/task-local output as an EULA exemption. The real
owner must establish applicable fee status and authorize release access/use;
source tests pass the switch only to inert functions, not the actual CLI.
The wrapper requires the caller-pinned staging receipt and exact five input
files, captures and checks their bytes, then compiles from a fresh private copy.
It checks those copied hashes immediately before and after the compiler call.
These are bounded filesystem checks, not a claim of an atomic filesystem lock.

Signing is optional and defaults to absent. A supplied certificate thumbprint
uses the owner's existing signing key through the SDK signtool; no certificate
is purchased, imported, or selected automatically. `sign_windows_artifact.ps1`
requires an explicit sign-release switch and a pinned EXE/MSI input hash. It
signs a new copy, verifies Authenticode, records both hashes, and preserves the
unsigned original. An optional timestamp endpoint must be explicit HTTPS.
The copied unsigned bytes and original input hash are checked again before any
signing credential is used; a changed copy is retained and refused.
The MSI wrapper can sign its completed MSI when given that explicit thumbprint.
Signing EXEs is a separate explicit release step; any archive containing signed
copies must have its package hashes regenerated and reviewed. Existing unsigned
ZIPs and their manifests are never relabeled as signed.

Actual MSI build, clean-host install/uninstall, shortcut property, runtime ID
binding, and signed-release trust are UNRUN. No user Start-menu/profile changes
or signing credentials were used to prepare this proposal.

## Applied implementation and evidence limits

The source scripts and existing `misc_12` carrier are applied. Root's
`outputs/windows-installer-validation/application.json` records the input-binding
v2 files, and `python.log` records 12 passing Python methods. Nine inert
PowerShell cases passed in `inert-powershell.json`; the later explicit WiX 7
gate passed 11 cases in `wix7-eula/inert.json`. Both receipts report zero actual
WiX/signing calls and no credential use. The positive acceptance switch was
forwarded to an inert mock only; it is not the owner's legal authorization.

These controls cover captured-payload/report binding, icon preflight, exact
five-file staging receipts, isolated compiler inputs, architecture-specific
component GUIDs, and copied-output byte checks before signing. The real owner
authorization and applicable fee status must be recorded before official WiX
access/use. No acquisition, real EULA acceptance, release ZIP, MSI compilation,
runtime/shortcut behavior, installation, or signing success is claimed here.

The three ordinary dev PE receipt is an earlier resource epoch, before later
consumer/toast/session edits. It validates embedded resources only and never
executed those binaries. It does not authorize labeling a current-epoch release
artifact, bootstrap, or installer as accepted. Keep its exact hashes separate
from new release/staging/tool receipts.

References: [WiX Package](https://docs.firegiant.com/wix/schema/wxs/package/),
[ShortcutProperty](https://docs.firegiant.com/wix/schema/wxs/shortcutproperty/),
[WiX build command](https://docs.firegiant.com/wix/tools/wixexe/).
