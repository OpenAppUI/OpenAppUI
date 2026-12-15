//! `cargo xtask audit-msrv` — the MSRV leg of public API audit stage S1
//! (hazard A34). It reads `[workspace.package] rust-version` and runs
//! `cargo +<that toolchain> check --workspace` ONLY when rustup already has
//! that toolchain installed; otherwise it reports "toolchain absent" and exits
//! 0. It never installs anything (`RUSTUP_AUTO_INSTALL=0`), never passes
//! `--target`, and builds into its own `target/msrv-<version>` directory so
//! the shared target is untouched. The syntax-floor twin is arm f of
//! `tests/misc_13/conf_api_publishable.rs`.

use std::path::Path;
use std::process::Command;

/// The declared MSRV, e.g. `"1.88"`.
pub fn declared_msrv(root: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|error| format!("read Cargo.toml: {error}"))?;
    let manifest: toml::Table = text
        .parse()
        .map_err(|error: toml::de::Error| format!("parse Cargo.toml: {error}"))?;
    manifest
        .get("workspace")
        .and_then(|w| w.get("package"))
        .and_then(|p| p.get("rust-version"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "Cargo.toml has no [workspace.package] rust-version".to_owned())
}

/// The installed toolchain (from `rustup toolchain list`) that IS `version`:
/// `1.88-<host>` or `1.88.<patch>-<host>`, never `1.880` or `1.8`.
pub fn installed_toolchain(list: &str, version: &str) -> Option<String> {
    list.lines()
        .filter_map(|line| line.split_whitespace().next())
        .find(|name| {
            let Some(rest) = name.strip_prefix(version) else {
                return false;
            };
            rest.starts_with('-')
                || (rest.starts_with('.')
                    && rest[1..]
                        .split('-')
                        .next()
                        .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())))
        })
        .map(str::to_owned)
}

/// Run the leg. 0 = checked clean or toolchain absent, 1 = the check failed, 2 = could not run.
pub fn run(root: &Path) -> i32 {
    let version = match declared_msrv(root) {
        Ok(v) => v,
        Err(error) => {
            eprintln!("[audit-msrv] {error}");
            return 2;
        }
    };
    let list = match Command::new("rustup")
        .args(["toolchain", "list"])
        .env("RUSTUP_AUTO_INSTALL", "0")
        .output()
    {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).into_owned()
        }
        Ok(_) | Err(_) => {
            eprintln!("[audit-msrv] TOOLCHAIN ABSENT — rustup is unavailable, so {version} cannot be checked (nothing installed)");
            return 0;
        }
    };
    let Some(toolchain) = installed_toolchain(&list, &version) else {
        eprintln!("[audit-msrv] TOOLCHAIN ABSENT — rust {version} is not installed; skipping (this leg never installs; `rustup toolchain install {version} --profile minimal` to enable it)");
        return 0;
    };
    let target = root.join("target").join(format!("msrv-{version}"));
    eprintln!(
        "[audit-msrv] cargo +{toolchain} check --workspace (target {})",
        target.display()
    );
    let status = Command::new("cargo")
        .arg(format!("+{toolchain}"))
        .args(["check", "--workspace"])
        .current_dir(root)
        .env("RUSTUP_AUTO_INSTALL", "0")
        .env_remove("RUSTUP_TOOLCHAIN")
        .env_remove("CARGO")
        .env("CARGO_TARGET_DIR", &target)
        .status();
    match status {
        Ok(status) if status.success() => {
            eprintln!("[audit-msrv] verdict: PASS (the workspace checks on {toolchain})");
            0
        }
        Ok(status) => {
            eprintln!("[audit-msrv] verdict: FAIL (cargo +{toolchain} check exit {status}); rust-version {version} is not the real floor");
            1
        }
        Err(error) => {
            eprintln!("[audit-msrv] spawn cargo +{toolchain}: {error}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exact_toolchain_is_found_and_neighbours_are_not() {
        let list = "stable-x86_64-unknown-linux-gnu (default)\n1.96-x86_64-unknown-linux-gnu (active)\n1.88-x86_64-unknown-linux-gnu\n";
        assert_eq!(
            installed_toolchain(list, "1.88").as_deref(),
            Some("1.88-x86_64-unknown-linux-gnu")
        );
        assert_eq!(
            installed_toolchain("1.88.0-x86_64-unknown-linux-gnu\n", "1.88").as_deref(),
            Some("1.88.0-x86_64-unknown-linux-gnu")
        );
        assert_eq!(
            installed_toolchain(
                "1.880-x86_64-unknown-linux-gnu\n1.8-x86_64-unknown-linux-gnu\n",
                "1.88"
            ),
            None
        );
        assert_eq!(
            installed_toolchain("1.96-x86_64-unknown-linux-gnu (active)\n", "1.88"),
            None,
            "absent is absent"
        );
    }

    #[test]
    fn the_declared_msrv_is_read_from_the_workspace_package() {
        let root = crate::walk::resolve_workspace_root();
        let version = declared_msrv(&root).unwrap();
        assert!(
            version.split('.').count() >= 2 && version.split('.').all(|p| p.parse::<u32>().is_ok()),
            "{version}"
        );
    }
}
