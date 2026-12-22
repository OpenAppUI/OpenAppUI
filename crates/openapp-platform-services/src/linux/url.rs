//! Portal/desktop URL launch and per-user scheme registration.

use crate::{Url, UrlService};
use openapp_platform::{linux::bus, PlatformError};
use std::path::Path;
use std::process::Command;

fn bounded_output(command: &mut Command) -> std::io::Result<std::process::Output> {
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output(),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "desktop registration deadline",
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

fn error(operation: &'static str, message: impl ToString) -> PlatformError {
    PlatformError::FileSystem {
        operation,
        message: message.to_string(),
    }
}

/// Spawn a desktop launcher, with a background reaper for its eventual status.
pub(crate) fn launch(target: &std::ffi::OsStr) -> Result<(), PlatformError> {
    let mut child = match Command::new("xdg-open").arg(target).spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Command::new("gio")
            .arg("open")
            .arg(target)
            .spawn()
            .map_err(|_| PlatformError::Unsupported {
                capability: "url_open",
                backend: "linux-no-xdg-open",
            })?,
        Err(e) => return Err(error("url_open", e)),
    };
    std::thread::spawn(move || {
        if let Ok(status) = child.wait() {
            if !status.success() {
                log::warn!("Linux desktop launcher exited with {status}");
            }
        }
    });
    Ok(())
}

/// Produce a desktop entry with spec-escaped Exec and a validated scheme.
pub fn desktop_entry_for_scheme(
    app_id: &str,
    scheme: &str,
    exe: &Path,
) -> Result<String, PlatformError> {
    crate::app_dir::validate_app_id(app_id, "url_register_scheme")?;
    crate::url::scheme_registry_entries(scheme, exe)?;
    let exe = exe
        .to_str()
        .ok_or_else(|| error("url_register_scheme", "Exec is not UTF-8"))?;
    if exe.contains(['\n', '\r', '\0']) {
        return Err(error(
            "url_register_scheme",
            "Exec contains a control character",
        ));
    }
    let entry = crate::desktop_entry::desktop_entry(
        app_id,
        app_id,
        Path::new(exe),
        app_id,
        &[],
        &[scheme],
    )?;
    Ok(entry.replace(" %U\n", " %u\n"))
}

// Preserve launcher metadata, localized keys and action groups verbatim while
// adding only this handler to the main group's MIME list.
fn with_scheme(entry: &str, scheme: &str) -> Result<String, PlatformError> {
    let mime = format!("x-scheme-handler/{}", scheme.to_ascii_lowercase());
    let mut lines = entry
        .split_inclusive('\n')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut main = None;
    let mut end = lines.len();
    let mut mime_line = None;
    let mut in_main = false;
    for (index, line) in lines.iter().enumerate() {
        let text = line.trim();
        if text.starts_with('[') && text.ends_with(']') {
            if in_main {
                end = index;
            }
            in_main = text == "[Desktop Entry]";
            if in_main && main.replace(index).is_some() {
                return Err(error(
                    "url_register_scheme",
                    "duplicate Desktop Entry group",
                ));
            }
        } else if in_main
            && text
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == "MimeType")
            && mime_line.replace(index).is_some()
        {
            return Err(error("url_register_scheme", "duplicate MimeType key"));
        }
    }
    let start = main.ok_or_else(|| error("url_register_scheme", "missing Desktop Entry group"))?;
    let newline = if lines[start].ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    if let Some(index) = mime_line {
        let value = lines[index].split_once('=').unwrap().1.trim();
        let mut types = value
            .split(';')
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>();
        if types.contains(&mime.as_str()) {
            return Ok(entry.to_owned());
        }
        types.push(&mime);
        lines[index] = format!("MimeType={};{newline}", types.join(";"));
    } else {
        // Insert before trailing blank lines and the next action group.
        while end > start + 1 && lines[end - 1].trim().is_empty() {
            end -= 1;
        }
        if end > 0 && !lines[end - 1].ends_with('\n') {
            lines[end - 1].push_str(newline);
        }
        lines.insert(end, format!("MimeType={mime};{newline}"));
    }
    Ok(lines.concat())
}

/// Linux URL service: the xdg-open / portal backend behind
/// [`crate::PlatformUrlService`] on Linux hosts. Outbound opens go through the desktop portal,
/// except a local file outside a sandbox, which goes to the desktop launcher;
/// inbound links arrive through `openapp_platform::launch_routes` and reach the
/// app's one inbound door, `WidgetApp::deep_links`.
#[derive(Default)]
pub struct LinuxUrlService {
    _private: (),
}

impl LinuxUrlService {
    /// Construct without touching the signal graph or desktop bus.
    pub fn new() -> Self {
        Self::default()
    }
}

fn portal_answers(connection: &zbus::blocking::Connection) -> bool {
    connection
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "NameHasOwner",
            &("org.freedesktop.portal.Desktop",),
        )
        .ok()
        .and_then(|m| m.body().deserialize().ok())
        .unwrap_or(false)
}

fn call_open_portal<B>(
    connection: &zbus::blocking::Connection,
    method: &str,
    body: &B,
) -> Result<(), PlatformError>
where
    B: zbus::export::serde::ser::Serialize + zbus::zvariant::DynamicType,
{
    connection
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.OpenURI"),
            method,
            body,
        )
        .map(|_| ())
        .map_err(|e| error("url_open_portal", e))
}

fn open_file_through_portal(
    connection: &zbus::blocking::Connection,
    url: &Url,
) -> Result<(), PlatformError> {
    let path = url
        .to_file_path()
        .map_err(|()| error("url_open_portal", "not a local file"))?;
    let file = std::fs::File::open(path).map_err(|e| error("url_open_portal", e))?;
    let options = std::collections::HashMap::<String, zbus::zvariant::Value<'_>>::new();
    call_open_portal(
        connection,
        "OpenFile",
        &("", zbus::zvariant::Fd::from(&file), options),
    )
}

impl crate::service_sealed::Sealed for LinuxUrlService {}
impl UrlService for LinuxUrlService {
    fn open(&self, url: &Url) -> Result<(), PlatformError> {
        // The portal's OpenURI refuses `file:` URIs. A local file goes to the
        // desktop launcher, or from inside a sandbox to the portal's OpenFile,
        // which takes the open file itself.
        let local = url.scheme() == "file";
        if !local || bus::is_sandboxed() {
            if let Some(connection) = bus::session().filter(portal_answers) {
                return if local {
                    open_file_through_portal(&connection, url)
                } else {
                    let options =
                        std::collections::HashMap::<String, zbus::zvariant::Value<'_>>::new();
                    call_open_portal(&connection, "OpenURI", &("", url.as_str(), options))
                };
            }
        }
        if bus::is_sandboxed() {
            return Err(PlatformError::Unsupported {
                capability: "url_open",
                backend: "linux-no-portal",
            });
        }
        launch(std::ffi::OsStr::new(url.as_str()))
    }

    fn register_scheme(&self, scheme: &str) -> Result<(), PlatformError> {
        if bus::is_sandboxed() {
            return Err(PlatformError::Unsupported {
                capability: "url_register_scheme",
                backend: "linux-sandbox-manifest",
            });
        }
        let app_id = crate::app_identity::current().ok_or_else(|| {
            error(
                "url_register_scheme",
                "set an app_id before registering a scheme",
            )
        })?;
        let exe = std::env::var_os("APPIMAGE")
            .map(std::path::PathBuf::from)
            .map(Ok)
            .unwrap_or_else(std::env::current_exe)
            .map_err(|e| error("url_register_scheme", e))?;
        let generated = desktop_entry_for_scheme(&app_id, scheme, &exe)?;
        let root = super::xdg_data_home()
            .ok_or_else(|| error("url_register_scheme", "no XDG_DATA_HOME or absolute HOME"))?
            .join("applications");
        std::fs::create_dir_all(&root).map_err(|e| error("url_register_scheme", e))?;
        let name = format!("{app_id}.desktop");
        let mut candidates = vec![root.join(&name)];
        // Copy the installed system launcher when creating a per-user override.
        // A synthetic entry with this same ID would shadow its name/icon/actions.
        let directories = std::env::var_os("XDG_DATA_DIRS")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        candidates.extend(
            std::env::split_paths(&directories)
                .filter(|path| path.is_absolute())
                .map(|path| path.join("applications").join(&name)),
        );
        let mut entry = generated;
        for path in candidates {
            match std::fs::read_to_string(path) {
                Ok(old) => {
                    entry = with_scheme(&old, scheme)?;
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(error("url_register_scheme", e)),
            }
        }
        crate::desktop_entry::install_desktop_entry(&app_id, &entry)?;
        let mime = format!("x-scheme-handler/{}", scheme.to_ascii_lowercase());
        let existing = bounded_output(Command::new("xdg-mime").args(["query", "default", &mime]))
            .map_err(|e| error("url_register_scheme", e))?;
        if !existing.status.success() {
            return Err(error("url_register_scheme", "xdg-mime query failed"));
        }
        if existing.stdout.iter().all(u8::is_ascii_whitespace) {
            let result = bounded_output(Command::new("xdg-mime").args([
                "default",
                &format!("{app_id}.desktop"),
                &mime,
            ]))
            .map_err(|e| error("url_register_scheme", e))?;
            if !result.status.success() {
                return Err(error("url_register_scheme", "xdg-mime default failed"));
            }
        }
        Ok(())
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::LinuxUrl
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_registration_preserves_launcher_metadata() {
        const CHILD: &str = "OPENAPP_URL_METADATA_CHILD";
        const ORIGINAL: &str = "# packaged launcher\n[Desktop Entry]\nType=Application\nName=Document Editor\nName[de]=Dokumenteditor\nExec=\"/opt/editor\" --open %U\nIcon=editor-icon\nTerminal=false\nCategories=Office;TextEditor;\nStartupNotify=true\nActions=New;\nX-Example=retained\nMimeType=text/plain;x-scheme-handler/old;\n\n[Desktop Action New]\nName=New document\nExec=\"/opt/editor\" --new\nMimeType=application/action-only;\n";
        if let Ok(case) = std::env::var(CHILD) {
            crate::app_identity::replace(Some(std::sync::Arc::from("com.openapp.MetadataProbe")))
                .unwrap();
            let user = super::super::xdg_data_home()
                .unwrap()
                .join("applications/com.openapp.MetadataProbe.desktop");
            let service = LinuxUrlService::new();
            service.register_scheme("newapp").unwrap();
            service.register_scheme("newapp").unwrap();
            service.register_scheme("another").unwrap();
            let updated = std::fs::read_to_string(&user).unwrap();
            if case == "missing" {
                assert!(!updated.contains("NoDisplay=true"));
                assert!(
                    updated.contains("MimeType=x-scheme-handler/newapp;x-scheme-handler/another;")
                );
            } else {
                let original = if case == "user" {
                    ORIGINAL.replace("Name=Document Editor", "Name=My Custom Editor")
                } else {
                    ORIGINAL.to_owned()
                };
                assert_eq!(updated, original.replace("MimeType=text/plain;x-scheme-handler/old;", "MimeType=text/plain;x-scheme-handler/old;x-scheme-handler/newapp;x-scheme-handler/another;"));
                let system = std::path::PathBuf::from(std::env::var_os("XDG_DATA_DIRS").unwrap())
                    .join("applications/com.openapp.MetadataProbe.desktop");
                assert_eq!(std::fs::read_to_string(system).unwrap(), ORIGINAL);
            }
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        for case in ["user", "system", "missing"] {
            let root = tempfile::tempdir().unwrap();
            let user = root.path().join("user/applications");
            let system = root.path().join("system/applications");
            std::fs::create_dir_all(&user).unwrap();
            std::fs::create_dir_all(&system).unwrap();
            if case != "missing" {
                std::fs::write(system.join("com.openapp.MetadataProbe.desktop"), ORIGINAL).unwrap();
            }
            if case == "user" {
                std::fs::write(
                    user.join("com.openapp.MetadataProbe.desktop"),
                    ORIGINAL.replace("Name=Document Editor", "Name=My Custom Editor"),
                )
                .unwrap();
            }
            let script = root.path().join("xdg-mime");
            std::fs::write(&script, "#!/bin/sh\nprintf 'other.desktop\\n'\n").unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
            let status = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "linux::url::tests::scheme_registration_preserves_launcher_metadata",
                    "--nocapture",
                ])
                .env(CHILD, case)
                .env("PATH", root.path())
                .env("XDG_DATA_HOME", root.path().join("user"))
                .env("XDG_DATA_DIRS", root.path().join("system"))
                .env_remove("FLATPAK_ID")
                .env_remove("SNAP")
                .status()
                .unwrap();
            assert!(status.success(), "metadata case {case}");
        }
    }

    #[test]
    fn scheme_registration_merges_and_preserves_existing_defaults() {
        const CHILD: &str = "OPENAPP_URL_REGISTRATION_CHILD";
        if !openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
            use std::os::unix::fs::PermissionsExt;
            let root =
                std::env::temp_dir().join(format!("openapp-url-register-{}", std::process::id()));
            std::fs::create_dir_all(&root).unwrap();
            let script = root.join("xdg-mime");
            std::fs::write(&script, "#!/bin/sh\nif [ \"$1\" = query ]; then\n /bin/cat \"$OPENAPP_TEST_DEFAULT\"\nelse\n printf '%s\\n' \"$2\" > \"$OPENAPP_TEST_DEFAULT\"\n printf '%s\\n' \"$2 $3\" >> \"$OPENAPP_TEST_REGISTRATIONS\"\nfi\n").unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
            std::fs::write(root.join("default"), "").unwrap();
            let result = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "linux::url::tests::scheme_registration_merges_and_preserves_existing_defaults",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .env("PATH", &root)
                .env("XDG_DATA_HOME", &root)
                .env("OPENAPP_TEST_DEFAULT", root.join("default"))
                .env("OPENAPP_TEST_REGISTRATIONS", root.join("registrations"))
                .env("APPIMAGE", "/tmp/App with $cash%/bin")
                .env_remove("FLATPAK_ID")
                .env_remove("SNAP")
                .status();
            std::fs::remove_dir_all(root).unwrap();
            assert!(result.unwrap().success());
            return;
        }
        crate::app_identity::replace(Some(std::sync::Arc::from("com.openapp.RegistrationProbe")))
            .unwrap();
        let service = LinuxUrlService::new();
        service.register_scheme("myapp").unwrap();
        let registrations = std::env::var_os("OPENAPP_TEST_REGISTRATIONS").unwrap();
        assert_eq!(
            std::fs::read_to_string(&registrations)
                .unwrap()
                .lines()
                .count(),
            1
        );
        std::fs::write(
            std::env::var_os("OPENAPP_TEST_DEFAULT").unwrap(),
            "other.desktop\n",
        )
        .unwrap();
        service.register_scheme("myapp").unwrap();
        service.register_scheme("myapp2").unwrap();
        assert_eq!(
            std::fs::read_to_string(registrations)
                .unwrap()
                .lines()
                .count(),
            1,
            "existing defaults are never replaced"
        );
        let entry = std::fs::read_to_string(
            super::super::xdg_data_home()
                .unwrap()
                .join("applications/com.openapp.RegistrationProbe.desktop"),
        )
        .unwrap();
        assert!(entry.contains("MimeType=x-scheme-handler/myapp;x-scheme-handler/myapp2;"));
        assert!(entry.contains("Exec=\"/tmp/App with \\\\$cash%%/bin\" %u"));
    }
    #[test]
    fn desktop_exec_is_quoted_and_scheme_validated() {
        let entry = desktop_entry_for_scheme(
            "com.example.App",
            "myapp",
            Path::new("/tmp/App with $cash%/bin"),
        )
        .unwrap();
        assert!(entry.contains("Exec=\"/tmp/App with \\\\$cash%%/bin\" %u"));
        assert!(entry.contains("MimeType=x-scheme-handler/myapp;"));
        assert!(desktop_entry_for_scheme("com.example.App", "myapp:", Path::new("/app")).is_err());
        assert!(desktop_entry_for_scheme("../App", "myapp", Path::new("/app")).is_err());
    }

    #[test]
    fn scheme_merge_changes_only_the_main_group_mime_types() {
        let original = "[Desktop Entry]\r\nType=Application\r\nName=Visible App\r\n\r\n[Desktop Action New]\r\nMimeType=text/action;\r\n";
        assert_eq!(
            with_scheme(original, "APP").unwrap(),
            original.replace(
                "Name=Visible App\r\n",
                "Name=Visible App\r\nMimeType=x-scheme-handler/app;\r\n"
            )
        );
        assert_eq!(
            with_scheme("[Desktop Entry]\nMimeType=text/plain;", "app").unwrap(),
            "[Desktop Entry]\nMimeType=text/plain;x-scheme-handler/app;\n"
        );
        assert!(with_scheme("[Other]\nName=App\n", "app").is_err());
        assert!(with_scheme("[Desktop Entry]\n[Desktop Entry]\n", "app").is_err());
        assert!(with_scheme(
            "[Desktop Entry]\nMimeType=text/plain;\nMimeType=application/pdf;\n",
            "app"
        )
        .is_err());
        let hidden = "[Desktop Entry]\nNoDisplay=true\nMimeType=x-scheme-handler/app;\n";
        assert_eq!(
            with_scheme(hidden, "app").unwrap(),
            hidden,
            "an explicitly hidden existing entry stays unchanged"
        );
    }
}
