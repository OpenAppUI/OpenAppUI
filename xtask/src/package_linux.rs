//! Metadata and Debian packages share the production Desktop Entry generator.
use std::path::{Path, PathBuf};

/// Generate a staging tree; `package-linux-deb` also invokes dpkg-deb.
pub fn run(command: &str, args: &[String]) -> i32 {
    match generate(command, args) {
        Ok(path) => {
            println!("{}", path.display());
            0
        }
        Err(error) => {
            eprintln!("{command}: {error}");
            1
        }
    }
}
fn generate(command: &str, args: &[String]) -> Result<PathBuf, String> {
    let option = |key: &str, default: &str| -> Result<String, String> {
        match args.iter().position(|arg| arg == key) {
            Some(index) => args
                .get(index + 1)
                .filter(|s| !s.starts_with("--"))
                .cloned()
                .ok_or_else(|| format!("missing value for {key}")),
            None => Ok(default.into()),
        }
    };
    let id = option("--app-id", "com.openapp.HelloWindow")?;
    let name = option("--name", "OpenApp Hello Window")?;
    let executable = option("--binary", "target/debug/hello-window")?;
    let output = PathBuf::from(option("--output", "target/linux-package")?);
    let version = option("--version", "0.1.0")?;
    let binary_name = Path::new(&executable)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("invalid binary name")?;
    if !binary_name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    {
        return Err("invalid binary name".into());
    }
    if !version.starts_with(|c: char| c.is_ascii_digit())
        || !version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".+~-".contains(c))
    {
        return Err("invalid Debian version".into());
    }
    let entry = openapp_platform_services::desktop_entry::desktop_entry(
        &id,
        &name,
        &PathBuf::from(format!("/usr/bin/{binary_name}")),
        &id,
        &[],
        &[],
    )
    .map_err(|e| e.to_string())?;
    let applications = output.join("usr/share/applications");
    let metainfo = output.join("usr/share/metainfo");
    let icons = output.join("usr/share/icons/hicolor/scalable/apps");
    for path in [&applications, &metainfo, &icons] {
        std::fs::create_dir_all(path).map_err(|e| e.to_string())?;
    }
    std::fs::write(applications.join(format!("{id}.desktop")), &entry)
        .map_err(|e| e.to_string())?;
    let xml = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    };
    std::fs::write(metainfo.join(format!("{id}.metainfo.xml")), format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<component type=\"desktop-application\">\n  <id>{}</id>\n  <metadata_license>CC0-1.0</metadata_license>\n  <project_license>Apache-2.0</project_license>\n  <name>{}</name>\n  <summary>A native OpenApp framework example</summary>\n  <description><p>This native desktop example demonstrates OpenApp window creation, text rendering and theme integration on Linux. It runs through X11 or Wayland and uses the same framework mechanisms as larger OpenApp applications.</p></description>\n  <launchable type=\"desktop-id\">{}.desktop</launchable>\n  <developer id=\"com.openapp\"><name>OpenApp contributors</name></developer>\n  <url type=\"homepage\">https://github.com/OpenAppUI/OpenAppUI</url>\n  <content_rating type=\"oars-1.1\"/>\n  <releases><release version=\"{}\" date=\"2026-10-05\"/></releases>\n</component>\n", xml(&id), xml(&name), xml(&id), xml(&version))).map_err(|e| e.to_string())?;
    std::fs::write(
        icons.join(format!("{id}.svg")),
        include_str!("../../packaging/linux/openapp.svg"),
    )
    .map_err(|e| e.to_string())?;
    if args.iter().any(|arg| arg == "--install") {
        openapp_platform_services::desktop_entry::install_desktop_entry(&id, &entry)
            .map_err(|e| e.to_string())?;
    }
    if command == "package-linux-meta" {
        return Ok(output);
    }
    use std::os::unix::fs::PermissionsExt;
    let bin = output.join("usr/bin");
    let control = output.join("DEBIAN");
    std::fs::create_dir_all(&bin)
        .and_then(|()| std::fs::create_dir_all(&control))
        .map_err(|e| e.to_string())?;
    std::fs::set_permissions(&control, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())?;
    std::fs::copy(&executable, bin.join(binary_name)).map_err(|e| e.to_string())?;
    check_runtime_floor(&bin.join(binary_name))?;
    let architecture = std::process::Command::new("dpkg")
        .arg("--print-architecture")
        .output()
        .map_err(|e| e.to_string())?;
    if !architecture.status.success() {
        return Err("dpkg architecture query failed".into());
    }
    let architecture = String::from_utf8(architecture.stdout).map_err(|e| e.to_string())?;
    let package = format!("openapp-{binary_name}").to_ascii_lowercase();
    std::fs::write(control.join("control"), format!("Package: {package}\nVersion: {version}\nSection: utils\nPriority: optional\nArchitecture: {}\nMaintainer: OpenApp contributors <openapp@users.noreply.github.com>\nDepends: libc6 (>= 2.39), libgcc-s1, libstdc++6 (>= 12), libfontconfig1, libfreetype6, libxkbcommon-x11-0, libwayland-client0\nRecommends: libvulkan1\nHomepage: https://github.com/OpenAppUI/OpenAppUI\nDescription: Native OpenApp framework example\n A desktop example for the OpenApp Rust framework.\n", architecture.trim())).map_err(|e| e.to_string())?;
    let documentation = output.join(format!("usr/share/doc/{package}"));
    std::fs::create_dir_all(&documentation).map_err(|e| e.to_string())?;
    std::fs::write(documentation.join("copyright"), "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\nUpstream-Name: OpenApp\nSource: https://github.com/OpenAppUI/OpenAppUI\n\nFiles: *\nCopyright: 2026 William Selna and OpenApp contributors\nLicense: Apache-2.0\n Licensed under the Apache License, Version 2.0 (the \"License\");\n you may not use this file except in compliance with the License.\n You may obtain a copy of the License at\n .\n     http://www.apache.org/licenses/LICENSE-2.0\n .\n Unless required by applicable law or agreed to in writing, software\n distributed under the License is distributed on an \"AS IS\" BASIS,\n WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.\n See the License for the specific language governing permissions and\n limitations under the License.\n .\n On Debian systems the full Apache-2.0 text is in\n /usr/share/common-licenses/Apache-2.0.\n").map_err(|e| e.to_string())?;
    std::fs::set_permissions(
        bin.join(binary_name),
        std::fs::Permissions::from_mode(0o755),
    )
    .map_err(|e| e.to_string())?;
    let status = std::process::Command::new("strip")
        .arg("--strip-unneeded")
        .arg(bin.join(binary_name))
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("strip failed".into());
    }
    let changelog = format!("{package} ({version}) unstable; urgency=medium\n\n  * Package the native OpenApp example.\n\n -- OpenApp contributors <openapp@users.noreply.github.com>  Mon, 05 Oct 2026 12:00:00 +0000\n");
    gzip(&documentation.join("changelog.gz"), changelog.as_bytes())?;
    let manual = output.join("usr/share/man/man1");
    std::fs::create_dir_all(&manual).map_err(|e| e.to_string())?;
    gzip(&manual.join(format!("{binary_name}.1.gz")), format!(".TH {binary_name} 1 \"2026-10-05\" \"OpenApp {version}\"\n.SH NAME\n{binary_name} \\- native OpenApp framework example\n.SH SYNOPSIS\n.B {binary_name}\n.SH DESCRIPTION\nDemonstrates native OpenApp windowing, text rendering and theme integration.\n.SH AUTHOR\nOpenApp contributors.\n").as_bytes())?;
    normalize_permissions(&output)?;
    let deb = output.with_extension("deb");
    let status = std::process::Command::new("dpkg-deb")
        .args(["--root-owner-group", "--build"])
        .arg(&output)
        .arg(&deb)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("dpkg-deb failed".into());
    }
    Ok(deb)
}

fn gzip(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut command = std::process::Command::new("gzip")
        .args(["-9", "-n", "-c"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::fs::File::create(path).map_err(|e| e.to_string())?)
        .spawn()
        .map_err(|e| e.to_string())?;
    command
        .stdin
        .take()
        .ok_or("gzip stdin")?
        .write_all(bytes)
        .map_err(|e| e.to_string())?;
    if command.wait().map_err(|e| e.to_string())?.success() {
        Ok(())
    } else {
        Err("gzip failed".into())
    }
}
fn normalize_permissions(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(path).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            normalize_permissions(&path)?;
        } else {
            let executable = path
                .parent()
                .is_some_and(|parent| parent.ends_with("usr/bin"));
            std::fs::set_permissions(
                path,
                std::fs::Permissions::from_mode(if executable { 0o755 } else { 0o644 }),
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

// Refuse to advertise Ubuntu 24.04 compatibility for a binary built against
// newer libc/C++ symbols. Release builders must use the oldest supported host.
fn check_runtime_floor(binary: &Path) -> Result<(), String> {
    let output = std::process::Command::new("readelf")
        .arg("--version-info")
        .arg(binary)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("readelf failed".into());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for (prefix, floor) in [("GLIBC_", vec![2, 39]), ("GLIBCXX_", vec![3, 4, 30])] {
        let latest = text
            .split_whitespace()
            .filter_map(|word| {
                word.strip_prefix(prefix)?
                    .split('.')
                    .map(str::parse::<u32>)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()
            })
            .max();
        if latest.is_some_and(|latest| latest > floor) {
            return Err(format!("binary exceeds the {prefix} runtime floor; build on Ubuntu 24.04 or an equivalent older sysroot"));
        }
    }
    Ok(())
}
