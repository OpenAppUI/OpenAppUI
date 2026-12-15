//! shared-mime-info filename globs and XDG default applications.

use crate::{MimeService, MimeType};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Debug)]
struct Glob {
    weight: u32,
    mime: MimeType,
    pattern: String,
    case_sensitive: bool,
}

/// A parsed filename database, with injectable XDG roots for fixtures.
#[derive(Default)]
pub struct MimeDb {
    globs: Vec<Glob>,
    roots: Vec<PathBuf>,
    config_roots: Vec<PathBuf>,
    desktops: Vec<String>,
}

impl MimeDb {
    /// Load globs2 and retain the XDG search paths for default-app queries.
    /// Roots are ordered from most to least preferred.
    pub fn load(
        data_roots: Vec<PathBuf>,
        config_roots: Vec<PathBuf>,
        desktops: Vec<String>,
    ) -> Self {
        let mut globs = Vec::new();
        for root in &data_roots {
            if let Ok(text) = std::fs::read_to_string(root.join("mime/globs2")) {
                for line in text.lines().filter(|line| !line.starts_with('#')) {
                    let mut fields = line.split(':');
                    let (Some(weight), Some(mime), Some(pattern)) =
                        (fields.next(), fields.next(), fields.next())
                    else {
                        continue;
                    };
                    let Ok(weight) = weight.parse() else {
                        continue;
                    };
                    if pattern.is_empty() {
                        continue;
                    }
                    let case_sensitive = fields
                        .next()
                        .is_some_and(|flags| flags.split(',').any(|flag| flag == "cs"));
                    globs.push(Glob {
                        weight,
                        mime: MimeType::from(mime),
                        pattern: pattern.into(),
                        case_sensitive,
                    });
                }
            }
        }
        // Stable sorting preserves the higher-priority XDG root for ties.
        globs.sort_by_key(|g| {
            (
                std::cmp::Reverse(g.weight),
                std::cmp::Reverse(g.pattern.len()),
            )
        });
        Self {
            globs,
            roots: data_roots,
            config_roots,
            desktops,
        }
    }

    /// Match a full filename with shared-mime-info weight and length precedence.
    pub fn from_filename(&self, name: &str) -> Option<MimeType> {
        self.globs
            .iter()
            .find(|glob| {
                let Ok(pattern) = std::ffi::CString::new(glob.pattern.as_str()) else {
                    return false;
                };
                let Ok(name) = std::ffi::CString::new(name) else {
                    return false;
                };
                let flags = if glob.case_sensitive {
                    0
                } else {
                    libc::FNM_CASEFOLD
                };
                // SAFETY: both C strings are NUL-terminated and live for the call.
                unsafe { libc::fnmatch(pattern.as_ptr(), name.as_ptr(), flags) == 0 }
            })
            .map(|glob| glob.mime.clone())
    }

    /// Resolve the first existing desktop entry in the Default Applications chain.
    pub fn default_app_for(&self, mime: &MimeType) -> Option<PathBuf> {
        let mut lists = Vec::new();
        for root in &self.config_roots {
            for desktop in &self.desktops {
                lists.push(root.join(format!("{}-mimeapps.list", desktop.to_ascii_lowercase())));
            }
            lists.push(root.join("mimeapps.list"));
        }
        for root in &self.roots {
            for desktop in &self.desktops {
                lists.push(
                    root.join("applications")
                        .join(format!("{}-mimeapps.list", desktop.to_ascii_lowercase())),
                );
            }
            lists.push(root.join("applications/mimeapps.list"));
            lists.push(root.join("applications/defaults.list"));
        }
        for list in lists {
            let Ok(text) = std::fs::read_to_string(list) else {
                continue;
            };
            let mut defaults = false;
            for line in text.lines().map(str::trim) {
                if line.starts_with('[') {
                    defaults = line == "[Default Applications]";
                    continue;
                }
                if !defaults || line.starts_with('#') {
                    continue;
                }
                let Some((key, value)) = line.split_once('=') else {
                    continue;
                };
                if key.trim() != mime.as_str() {
                    continue;
                }
                for entry in value.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                    if entry.contains(['/', '\\']) || !entry.ends_with(".desktop") {
                        continue;
                    }
                    for root in &self.roots {
                        let path = root.join("applications").join(entry);
                        if path.is_file() {
                            let hidden = std::fs::read_to_string(&path).ok().is_some_and(|s| {
                                s.lines().any(|line| line.trim() == "Hidden=true")
                            });
                            if !hidden {
                                return Some(path);
                            }
                            break;
                        }
                    }
                }
            }
        }
        None
    }
}

fn roots(env: &str, fallback: &str) -> Vec<PathBuf> {
    std::env::split_paths(
        &openapp_env::var_os(env)
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| fallback.into()),
    )
    .filter(|p| p.is_absolute())
    .collect()
}

static DB: OnceLock<Arc<MimeDb>> = OnceLock::new();

/// Linux MIME service, sharing a once-loaded database between transient queries.
pub struct LinuxMimeService {
    db: Arc<MimeDb>,
}

impl LinuxMimeService {
    /// Load the host's XDG database on first use.
    pub fn new() -> Self {
        Self {
            db: DB
                .get_or_init(|| {
                    let mut data = super::xdg_data_home().into_iter().collect::<Vec<_>>();
                    data.extend(roots("XDG_DATA_DIRS", "/usr/local/share:/usr/share"));
                    let config_home = openapp_env::var_os("XDG_CONFIG_HOME")
                        .map(PathBuf::from)
                        .filter(|p| p.is_absolute())
                        .or_else(|| {
                            openapp_env::var_os("HOME")
                                .map(PathBuf::from)
                                .filter(|p| p.is_absolute())
                                .map(|p| p.join(".config"))
                        });
                    let mut config = config_home.into_iter().collect::<Vec<_>>();
                    config.extend(roots("XDG_CONFIG_DIRS", "/etc/xdg"));
                    let desktops = openapp_env::var("XDG_CURRENT_DESKTOP")
                        .unwrap_or_default()
                        .split(':')
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect();
                    Arc::new(MimeDb::load(data, config, desktops))
                })
                .clone(),
        }
    }
}

impl Default for LinuxMimeService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for LinuxMimeService {}
impl MimeService for LinuxMimeService {
    fn from_extension(&self, ext: &str) -> Option<MimeType> {
        let ext = crate::mime::normalize_extension(ext);
        self.db
            .from_filename(&format!("openapp.{ext}"))
            .or_else(|| crate::mime::static_mime_for_extension(&ext))
    }
    fn from_path(&self, path: &Path) -> Option<MimeType> {
        path.file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| self.db.from_filename(n))
            .or_else(|| {
                path.extension()
                    .and_then(|e| e.to_str())
                    .and_then(crate::mime::static_mime_for_extension)
            })
    }
    fn default_app_for(&self, mime: &MimeType) -> Option<PathBuf> {
        self.db.default_app_for(mime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn globs_and_default_application_precedence() {
        let root = std::env::temp_dir().join(format!("openapp-mime-{}", std::process::id()));
        std::fs::create_dir_all(root.join("mime")).unwrap();
        std::fs::create_dir_all(root.join("applications")).unwrap();
        std::fs::write(
            root.join("mime/globs2"),
            "50:image/png:*.png\n50:text/x-makefile:Makefile:cs\n80:text/special:*.special.png\n",
        )
        .unwrap();
        std::fs::write(root.join("mimeapps.list"), "[Added Associations]\nimage/png=wrong.desktop;\n[Default Applications]\nimage/png=missing.desktop;viewer.desktop;\n").unwrap();
        std::fs::write(
            root.join("applications/viewer.desktop"),
            "[Desktop Entry]\nType=Application\n",
        )
        .unwrap();
        let db = MimeDb::load(vec![root.clone()], vec![root.clone()], vec!["GNOME".into()]);
        assert_eq!(
            db.from_filename("IMAGE.PNG"),
            Some(MimeType::from("image/png"))
        );
        assert_eq!(
            db.from_filename("Makefile"),
            Some(MimeType::from("text/x-makefile"))
        );
        assert_eq!(db.from_filename("makefile"), None);
        assert_eq!(
            db.from_filename("a.special.png"),
            Some(MimeType::from("text/special"))
        );
        assert_eq!(
            db.default_app_for(&MimeType::from("image/png")),
            Some(root.join("applications/viewer.desktop"))
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
