//! Desktop Entry specification string generation, shared by packaging and URL registration.

use openapp_platform::PlatformError;
use std::path::Path;

fn invalid(message: &str) -> PlatformError {
    PlatformError::FileSystem {
        operation: "desktop_entry",
        message: message.into(),
    }
}
fn value(text: &str) -> Result<String, PlatformError> {
    if text.contains(['\0', '\n', '\r']) {
        return Err(invalid("desktop value contains a control character"));
    }
    Ok(text.replace('\\', "\\\\"))
}

/// Generate a desktop entry with two-layer Exec quoting and validated MIME/scheme lists.
pub fn desktop_entry(
    app_id: &str,
    name: &str,
    exe: &Path,
    icon: &str,
    mime_types: &[&str],
    schemes: &[&str],
) -> Result<String, PlatformError> {
    crate::app_dir::validate_app_id(app_id, "desktop_entry")?;
    if !app_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(invalid("invalid desktop id"));
    }
    let exe = exe.to_str().ok_or_else(|| invalid("Exec is not UTF-8"))?;
    value(exe)?;
    let mut quoted = String::new();
    for c in exe.chars() {
        match c {
            '\\' => quoted.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    let mut mimes = Vec::new();
    for mime in mime_types {
        if !mime.contains('/')
            || !mime
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/.+-_".contains(c))
        {
            return Err(invalid("invalid MIME type"));
        }
        mimes.push((*mime).to_string());
    }
    for scheme in schemes {
        let valid = scheme
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
        if !valid {
            return Err(invalid("invalid URL scheme"));
        }
        mimes.push(format!("x-scheme-handler/{}", scheme.to_ascii_lowercase()));
    }
    mimes.sort();
    mimes.dedup();
    let mime_line = if mimes.is_empty() {
        String::new()
    } else {
        format!("MimeType={};\n", mimes.join(";"))
    };
    Ok(format!("[Desktop Entry]\nType=Application\nName={}\nExec=\"{quoted}\" %U\nIcon={}\nTerminal=false\nCategories=Utility;\n{mime_line}", value(name)?, value(icon)?))
}

/// Install desktop metadata into this user's XDG applications directory, explicitly opt-in.
#[cfg(target_os = "linux")]
pub fn install_desktop_entry(
    app_id: &str,
    content: &str,
) -> Result<std::path::PathBuf, PlatformError> {
    crate::app_dir::validate_app_id(app_id, "desktop_entry")?;
    if !app_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(invalid("invalid desktop id"));
    }
    let directory = crate::linux::xdg_data_home()
        .ok_or_else(|| invalid("no XDG data home"))?
        .join("applications");
    std::fs::create_dir_all(&directory).map_err(|e| invalid(&e.to_string()))?;
    let path = directory.join(format!("{app_id}.desktop"));
    // Desktop metadata retains its explicit 0644 mode and file-sync policy.
    crate::atomic_file::replace(
        &path,
        content.as_bytes(),
        crate::atomic_file::ReplaceOptions::DESKTOP_ENTRY,
    )
    .map_err(|e| invalid(&e.to_string()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escaping_and_validation() {
        let entry = desktop_entry(
            "com.example.App",
            "An App",
            Path::new("/opt/a $b%.bin"),
            "com.example.App",
            &["application/pdf"],
            &["app"],
        )
        .unwrap();
        assert!(entry.contains("Exec=\"/opt/a \\\\$b%%.bin\" %U"));
        assert!(entry.contains("MimeType=application/pdf;x-scheme-handler/app;"));
        assert!(desktop_entry("../bad", "x", Path::new("/bin/x"), "x", &[], &[]).is_err());
        assert!(desktop_entry(
            "com.example.App",
            "x\nExec=bad",
            Path::new("/bin/x"),
            "x",
            &[],
            &[]
        )
        .is_err());
    }
}
