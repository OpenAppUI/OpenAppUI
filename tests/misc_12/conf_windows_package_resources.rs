//! WIN-PKG-RESOURCES: existing-family carrier for independent resource semantics.
use std::{path::Path, process::Command};

/// The interpreter the packaging script gates run under: `OPENAPP_PACKAGING_PYTHON`
/// when set, else `python3`, else `python` — one door on every host.
fn packaging_python() -> std::ffi::OsString {
    if let Some(explicit) = std::env::var_os("OPENAPP_PACKAGING_PYTHON") {
        return explicit;
    }
    for candidate in ["python3", "python"] {
        if Command::new(candidate)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return candidate.into();
        }
    }
    "python3".into()
}

#[test]
fn windows_resource_manifest_version_and_icon_provenance_controls() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let python = packaging_python();
    let output = Command::new(python)
        .arg("-B")
        .arg("scripts/test_windows_resources.py")
        .current_dir(root)
        .output()
        .expect("Python required by the workspace script gates");
    assert!(
        output.status.success(),
        "resource semantics controls failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn windows_unsigned_package_and_installer_identity_controls() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let python = packaging_python();
    let output = Command::new(python)
        .arg("-B")
        .arg("scripts/test_package_windows.py")
        .current_dir(root)
        .output()
        .expect("Python required by the workspace script gates");
    assert!(
        output.status.success(),
        "unsigned package controls failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

// WIN-PKG-RESOURCES: Windows path/PowerShell controls invoke only inert tool mocks.
#[cfg(target_os = "windows")]
#[test]
fn windows_installer_and_signer_input_guards_are_inert() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let shell =
        std::env::var_os("OPENAPP_PACKAGING_POWERSHELL").unwrap_or_else(|| "powershell".into());
    let command="& ([ScriptBlock]::Create([IO.File]::ReadAllText('scripts/test_windows_installer_guards.ps1'))) -CandidateScripts ([IO.Path]::GetFullPath('scripts'))";
    let output = Command::new(shell)
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            command,
        ])
        .current_dir(root)
        .output()
        .expect("PowerShell required for Windows-only inert script controls");
    assert!(
        output.status.success(),
        "inert installer guards failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
