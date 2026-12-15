//! Framework environment settings: one shipping reader and one boolean parser.
//! Flags have explicit defaults and strict, case/space-insensitive values.
//! Unknown values warn once through the runtime log channel and read the default.
//! Configuration values keep their OS/UTF-8 form.
#![forbid(unsafe_code)]
#![deny(missing_docs)]
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    sync::{Mutex, OnceLock},
};

/// The declared value of an unset or unrecognised boolean setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Default {
    /// Disabled unless a recognised enabling value is supplied.
    Off,
    /// Enabled unless a recognised disabling value is supplied.
    On,
}
impl Default {
    fn enabled(self) -> bool {
        self == Self::On
    }
}

/// The interpretation of a framework setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind {
    /// A boolean flag with its established unset/unknown policy.
    Flag {
        /// The setting's explicit default.
        default: Default,
    },
    /// A file or directory path, preserving OS strings.
    Path,
    /// A numeric configuration value parsed by its owning subsystem.
    Number,
    /// A string configuration value parsed by its owning subsystem.
    Text,
}
/// One documented environment setting read by the framework.
#[derive(Clone, Copy, Debug)]
pub struct Setting {
    /// Exact environment variable name.
    pub name: &'static str,
    /// Interpretation and established default.
    pub kind: SettingKind,
    /// Observable purpose.
    pub meaning: &'static str,
}
/// Framework settings, including diagnostics, captures and configuration.
pub const SETTINGS: &[Setting] = &[
    Setting { name: "OPENAPP_A11Y_STRICT", kind: SettingKind::Flag { default: Default::Off }, meaning: "Debug builds: panic when a published interactive control has no accessible name" },
    Setting { name: "OPENAPP_DUMP_PRESENT", kind: SettingKind::Path, meaning: "Software presenter: write each presented buffer to this path, raw (little-endian u32 width, height, then one 0x00RRGGBB u32 per pixel)" },
    Setting { name: "OPENAPP_TEST_FONT_HINTING", kind: SettingKind::Text, meaning: "Test-support builds only: select the font hinting policy" },
    Setting { name: "DESKTOP_STARTUP_ID", kind: SettingKind::Text, meaning: "X11 startup notification identifier" },
    Setting { name: "FLATPAK_ID", kind: SettingKind::Text, meaning: "Application identity supplied by the Flatpak sandbox" },
    Setting { name: "OPENAPP_ATSPI_DEBUG", kind: SettingKind::Flag { default: Default::Off }, meaning: "Log native accessibility node discovery" },
    Setting { name: "OPENAPP_CLIPBOARD_CHILD", kind: SettingKind::Flag { default: Default::Off }, meaning: "Run the isolated native clipboard witness" },
    Setting { name: "OPENAPP_FILE_DIALOG_CHILD", kind: SettingKind::Flag { default: Default::Off }, meaning: "Run the isolated file-dialog protocol witness" },
    Setting { name: "OPENAPP_GEOMETRY_RESTORE_CHILD", kind: SettingKind::Flag { default: Default::Off }, meaning: "Run the persisted window geometry restoration witness" },
    Setting { name: "OPENAPP_LIFECYCLE_CHILD", kind: SettingKind::Flag { default: Default::Off }, meaning: "Run the graceful termination window witness" },
    Setting { name: "OPENAPP_LINUX_DEFAULT_SPELL_CHILD", kind: SettingKind::Flag { default: Default::Off }, meaning: "Run the default Linux spell-provider witness" },
    Setting { name: "OPENAPP_LINUX_DESKTOP_CHILD", kind: SettingKind::Flag { default: Default::Off }, meaning: "Run the isolated Linux desktop-service witness" },
    Setting { name: "OPENAPP_LINUX_MONOSPACE_WITNESS_CHILD", kind: SettingKind::Flag { default: Default::Off }, meaning: "Run the isolated Linux monospace-alias witness" },
    Setting { name: "OPENAPP_NATIVE_PRESENT_CHILD", kind: SettingKind::Flag { default: Default::Off }, meaning: "Run the native softbuffer pixel witness" },
    Setting { name: "OPENAPP_NATIVE_SERVICES_CHILD", kind: SettingKind::Flag { default: Default::Off }, meaning: "Run the isolated notifications and tray witness" },
    Setting { name: "OPENAPP_TEST_BUS_ABSENT", kind: SettingKind::Flag { default: Default::Off }, meaning: "Test-support builds only: run the bounded missing-session-bus witness" },
    Setting { name: "OPENAPP_TEST_PRIVATE_BUS", kind: SettingKind::Flag { default: Default::Off }, meaning: "Test-support builds only: run the private session-bus witness" },
    Setting { name: "OPENAPP_URL_REGISTRATION_CHILD", kind: SettingKind::Flag { default: Default::Off }, meaning: "Test-support builds only: run the isolated URL scheme registration witness" },
    Setting { name: "OPENAPP_WESTON_CAPTURE", kind: SettingKind::Flag { default: Default::Off }, meaning: "Enable headless Weston frame capture" },
    Setting { name: "SNAP", kind: SettingKind::Path, meaning: "Installed Snap directory supplied by its sandbox" },
    Setting { name: "WAYLAND_DEBUG", kind: SettingKind::Text, meaning: "Wayland protocol debug mode" },
    Setting { name: "WAYLAND_DISPLAY", kind: SettingKind::Path, meaning: "Wayland compositor socket name" },
    Setting { name: "WAYLAND_SOCKET", kind: SettingKind::Number, meaning: "Inherited Wayland connection file descriptor" },
    Setting { name: "XDG_ACTIVATION_TOKEN", kind: SettingKind::Text, meaning: "Compositor activation token for the initial window" },
    Setting { name: "OPENAPP_AX_DEBUG", kind: SettingKind::Flag { default: Default::Off }, meaning: "Log accessibility scroll/publication diagnostics" },
    Setting { name: "OPENAPP_BOUNDARY_DUAL_WALK", kind: SettingKind::Flag { default: Default::Off }, meaning: "Cross-check canonical boundary geometry" },
    Setting { name: "OPENAPP_SHADOW_DUAL_WALK", kind: SettingKind::Flag { default: Default::Off }, meaning: "Cross-check structural placement" },
    Setting { name: "OPENAPP_COMMIT_DUAL_WALK", kind: SettingKind::Flag { default: Default::Off }, meaning: "Cross-check geometry commits" },
    Setting { name: "OPENAPP_DUMP_BOUNDS_TEXT", kind: SettingKind::Flag { default: Default::Off }, meaning: "Dump text geometry bounds" },
    Setting { name: "OPENAPP_DEVTOOLS_DISABLE_INSTALL", kind: SettingKind::Flag { default: Default::Off }, meaning: "Test-support builds only: refuse the DevTools install through its test door" },
    Setting { name: "OPENAPP_DEVTOOLS_OPEN_IDEMPOTENT_REVERT", kind: SettingKind::Flag { default: Default::Off }, meaning: "Test-support builds only: revert the DevTools idempotent-open control" },
    Setting { name: "OPENAPP_TEST_COMPOSITOR_FRAMEBUFFER", kind: SettingKind::Flag { default: Default::Off }, meaning: "Test-support builds only: headless framebuffer reads render the frame through the GPU compositor" },
    Setting { name: "OPENAPP_LAYOUT_BOUNDS_OVERLAY", kind: SettingKind::Flag { default: Default::Off }, meaning: "Enable layout-bounds overlay" },
    Setting { name: "OPENAPP_DUMP_FRAME_NUMBERED", kind: SettingKind::Flag { default: Default::Off }, meaning: "Give frame dumps monotonically numbered suffixes" },
    Setting { name: "OPENAPP_DISABLE_AUTO_INSTALL_DEFAULT_FACTORIES", kind: SettingKind::Flag { default: Default::Off }, meaning: "Disable default service factories" },
    Setting { name: "OPENAPP_DISABLE_POWER_SERVICE_INSTALL", kind: SettingKind::Flag { default: Default::Off }, meaning: "Disable automatic power-service integration" },
    Setting { name: "OPENAPP_COMPACT_MEMORY", kind: SettingKind::Flag { default: Default::On }, meaning: "macOS: restart at launch in the system allocator's space-efficient mode; established enabled default" },
    Setting { name: "MallocSpaceEfficient", kind: SettingKind::Text, meaning: "macOS system allocator mode; when set by the launcher the framework does not restart the process" },
    Setting { name: "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT", kind: SettingKind::Flag { default: Default::On }, meaning: "Enable partial repaint; established default ON" },
    Setting { name: "OPENAPP_HEADLESS_DUMPS", kind: SettingKind::Flag { default: Default::On }, meaning: "Write headless failure evidence; established default ON" },
    Setting { name: "OPENAPP_DUMP_FRAME", kind: SettingKind::Path, meaning: "Write each rendered frame to this PNG path" },
    Setting { name: "OPENAPP_DUMP_DIR", kind: SettingKind::Path, meaning: "Directory for headless failure evidence" },
    Setting { name: "OPENAPP_IME_TRACE", kind: SettingKind::Path, meaning: "Write IME tracing to this path" },
    Setting { name: "OPENAPP_RECORD_INPUT", kind: SettingKind::Path, meaning: "Write captured input to this path" },
    Setting { name: "OPENAPP_I18N_DIR", kind: SettingKind::Path, meaning: "Build-time locale catalog directory override" },
    Setting { name: "OPENAPP_W413_CAPTURE_DIR", kind: SettingKind::Path, meaning: "Disabled-pixel review capture directory" },
    Setting { name: "OPENAPP_W413_CAPTURE_LEG", kind: SettingKind::Text, meaning: "Disabled-pixel review capture leg" },
    Setting { name: "OPENAPP_TEST_FONT", kind: SettingKind::Text, meaning: "Pinned test typography selector" },
    Setting { name: "OPENAPP_TRACE_STDERR", kind: SettingKind::Text, meaning: "Stderr tracing filter specification" },
    Setting { name: "OPENAPP_TRACE_MIN_US", kind: SettingKind::Number, meaning: "Minimum trace duration in microseconds" },
    Setting { name: "OPENAPP_DISCOVERY_SAMPLES", kind: SettingKind::Number, meaning: "Geometry discovery benchmark sample count" },
    Setting { name: "OPENAPP_W407_WAKE_DIAGNOSTIC", kind: SettingKind::Flag { default: Default::Off }, meaning: "Enable tooltip wake diagnostics" },
    Setting { name: "OPENAPP_RTL_TRACE_STROKES", kind: SettingKind::Flag { default: Default::Off }, meaning: "Trace RTL sweep stroke submissions" },
    Setting { name: "OPENAPP_W601_HIERARCHY_DIRTY_DIAGNOSTIC", kind: SettingKind::Flag { default: Default::Off }, meaning: "Enable typography invalidation diagnostics" },
    Setting { name: "OPENAPP_SPELL_TLS_CHILD", kind: SettingKind::Flag { default: Default::Off }, meaning: "Test-support builds only: run the spell-runner teardown subprocess witness" },
    Setting { name: "OPENAPP_W5108_CHILD", kind: SettingKind::Flag { default: Default::Off }, meaning: "Run the locale formatting subprocess witness" },
    Setting { name: "OPENAPP_RTL_CAPTURE_DIR", kind: SettingKind::Path, meaning: "Directory for RTL sweep captures" },
    Setting { name: "OPENAPP_V22_CAPTURE_DIR", kind: SettingKind::Path, meaning: "Directory for popup and palette captures" },
    Setting { name: "OPENAPP_REFERENCE_OUTPUT", kind: SettingKind::Path, meaning: "Directory for named runtime reference frames" },
    Setting { name: "OPENAPP_COMBOBOX_LOOK", kind: SettingKind::Path, meaning: "Directory for Combobox popup comparison captures" },
    Setting { name: "OPENAPP_CHIP_GROUP_LOOK", kind: SettingKind::Path, meaning: "Directory for ChipGroup state comparison captures" },
    Setting { name: "OPENAPP_W414_CAPTURE_DIR", kind: SettingKind::Path, meaning: "Directory for paint evidence captures" },
    Setting { name: "OPENAPP_W412_CAPTURE_DIR", kind: SettingKind::Path, meaning: "Directory for absolute-geometry evidence captures" },
    Setting { name: "OPENAPP_W414_CAPTURE_LEG", kind: SettingKind::Text, meaning: "Paint evidence capture leg" },
    Setting { name: "OPENAPP_W412_CAPTURE_LEG", kind: SettingKind::Text, meaning: "Absolute-geometry evidence capture leg" },
    Setting { name: "P49_F10_PROBE", kind: SettingKind::Flag { default: Default::Off }, meaning: "Test-only AP18: substitute EventLog data pixels with empty hints to prove the oracle fails" },
 ];

/// Read a UTF-8 configuration value without duplicating environment access.
pub fn var(name: &str) -> Result<String, std::env::VarError> {
    std::env::var(name)
}
/// Read a configuration value preserving its native OS representation.
pub fn var_os(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}
/// Classify a present boolean: unknown values have no boolean interpretation.
pub fn parse_flag(value: &OsStr) -> Option<bool> {
    let value = value.to_str()?.trim();
    if ["1", "true", "on"]
        .iter()
        .any(|on| value.eq_ignore_ascii_case(on))
    {
        Some(true)
    } else if value.is_empty()
        || ["0", "false", "off"]
            .iter()
            .any(|off| value.eq_ignore_ascii_case(off))
    {
        Some(false)
    } else {
        None
    }
}
/// Read a boolean setting using its explicit unset/unknown default.
/// Unknown values emit one runtime diagnostic per (name, native value) for
/// the process lifetime; repeated reads do not cache the setting's value.
pub fn env_flag(name: &str, default: Default) -> bool {
    let Some(value) = std::env::var_os(name) else {
        return default.enabled();
    };
    if let Some(enabled) = parse_flag(&value) {
        return enabled;
    }
    static REPORTED: OnceLock<Mutex<HashSet<(String, OsString)>>> = OnceLock::new();
    let first = REPORTED
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert((name.to_owned(), value.clone()));
    // Release the registry lock before calling a possibly re-entrant logger.
    if first {
        log::warn!(
            "environment flag {name} has unknown value {value:?}; using default {default:?}"
        );
    }
    default.enabled()
}
/// Whether a registered path, text or numeric configuration value was supplied.
/// This is configuration availability, never boolean flag enablement. A flag
/// or an unregistered name is refused so this cannot be a presence bypass.
pub fn configured(name: &str) -> bool {
    let setting = SETTINGS
        .iter()
        .find(|setting| setting.name == name)
        .unwrap_or_else(|| panic!("unregistered environment configuration {name}"));
    assert!(
        !matches!(setting.kind, SettingKind::Flag { .. }),
        "{name} is a flag; use env_flag with its default"
    );
    std::env::var_os(name).is_some()
}

/// Shared directory policy for test evidence. This does not create the directory.
pub fn dump_dir(tag: &str) -> std::path::PathBuf {
    var_os("OPENAPP_DUMP_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("openapp-framedumps"))
        .join(tag)
}
/// Where the headless harness writes a failing test's dump bundle:
/// `<dump_dir root>/headless-failures/<test>`, the test name reduced to one
/// safe path component (`::`, `<`, `>`, spaces become `_`). Not created here.
pub fn failure_dump_dir(test: &str) -> std::path::PathBuf {
    let component: String = test
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    dump_dir("headless-failures").join(component)
}
/// Path and numbering policy for painter frame diagnostics, sampled per frame.
pub fn frame_dump_policy() -> Option<(std::path::PathBuf, bool)> {
    Some((
        std::path::PathBuf::from(var_os("OPENAPP_DUMP_FRAME")?),
        env_flag("OPENAPP_DUMP_FRAME_NUMBERED", Default::Off),
    ))
}
/// Path policy for the presented-buffer diagnostic (`OPENAPP_DUMP_PRESENT`),
/// sampled per present — the one reader beside the frame dump's.
pub fn present_dump_path() -> Option<std::path::PathBuf> {
    var_os("OPENAPP_DUMP_PRESENT").map(std::path::PathBuf::from)
}
/// Whether the DevTools bounds diagnostic includes text geometry.
pub fn dump_bounds_text() -> bool {
    env_flag("OPENAPP_DUMP_BOUNDS_TEXT", Default::Off)
}
