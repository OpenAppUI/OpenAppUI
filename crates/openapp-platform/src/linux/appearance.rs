//! Linux Settings portal appearance and accessibility bridge.

use super::bus::{self, SignalSubscription};
use crate::accessibility::AccessibilityPreferencesSnapshot;
use openapp_style::platform_bridge::{self, ThemeFanout};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use zbus::zvariant::OwnedValue;

const APPEARANCE: &str = "org.freedesktop.appearance";
type Observer = Box<dyn Fn(AccessibilityPreferencesSnapshot) + Send + Sync>;

/// Desktop session kind; X11 already incorporates desktop text scale in DPI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionKind {
    /// X11's Xft.dpi includes the GNOME text-scaling factor.
    X11,
    /// Wayland reports output scale separately from text scale.
    Wayland,
}

/// Settings captured from the portal and desktop fallbacks.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    /// Portal numeric preferences, keyed by setting name.
    pub portal: HashMap<String, u32>,
    /// GTK theme name from the environment or gsettings.
    pub gtk_theme: String,
    /// GNOME high-contrast preference.
    pub high_contrast: bool,
    /// GNOME animation preference, when available.
    pub enable_animations: Option<bool>,
    /// KDE's duration factor, when available.
    pub animation_duration_factor: Option<f32>,
    /// GNOME text-scaling factor, when available.
    pub text_scale: Option<f32>,
}

/// Portal dark scheme wins; no preference/light uses the GTK fallback.
pub fn scheme_from_portal(value: Option<u32>, gtk_theme: &str) -> bool {
    value == Some(1)
        || gtk_theme.to_ascii_lowercase().contains(":dark")
        || gtk_theme.to_ascii_lowercase().ends_with("-dark")
}

/// Map portal, GNOME and KDE preferences without applying X11 text scale twice.
pub fn snapshot_from_settings(
    settings: &Settings,
    session: SessionKind,
) -> AccessibilityPreferencesSnapshot {
    // The one host-neutral range every platform's text scale is sanitized to.
    let scale =
        crate::accessibility::sanitize_text_scale(f64::from(settings.text_scale.unwrap_or(1.0)));
    AccessibilityPreferencesSnapshot {
        increase_contrast: settings.portal.get("contrast") == Some(&1)
            || settings.high_contrast
            || settings.gtk_theme.starts_with("HighContrast"),
        reduce_motion: settings.portal.get("reduced-motion") == Some(&1)
            || settings.enable_animations == Some(false)
            || settings.animation_duration_factor == Some(0.0),
        reduce_transparency: false,
        text_scale: if session == SessionKind::X11 {
            1.0
        } else {
            scale
        },
        chosen_system_colors: None,
    }
}

thread_local! {
    static SETTINGS: RefCell<Option<Settings>> = const { RefCell::new(None) };
    static SUBSCRIPTION: RefCell<Option<SignalSubscription>> = const { RefCell::new(None) };
    static OBSERVERS: RefCell<Vec<std::rc::Rc<Observer>>> = const { RefCell::new(Vec::new()) };
    static FANOUT: ThemeFanout = ThemeFanout::new();
    static PENDING_THEME: Cell<Option<bool>> = const { Cell::new(None) };
}

fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                return String::from_utf8(child.wait_with_output().ok()?.stdout)
                    .ok()
                    .map(|s| s.trim().trim_matches('\'').to_string())
            }
            Ok(Some(_)) | Err(_) => return None,
            _ if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

fn read_portal(connection: &zbus::blocking::Connection, key: &str) -> Option<u32> {
    let proxy = zbus::blocking::Proxy::new(
        connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
    .ok()?;
    let value = proxy
        .call::<_, _, OwnedValue>("ReadOne", &(APPEARANCE, key))
        .or_else(|_| proxy.call::<_, _, OwnedValue>("Read", &(APPEARANCE, key)))
        .ok()?;
    if let Ok(value) = u32::try_from(&value) {
        return Some(value);
    }
    // Old Read returns a variant containing another variant.
    if let zbus::zvariant::Value::Value(inner) = &*value {
        u32::try_from(inner.as_ref()).ok()
    } else {
        None
    }
}

fn session_kind() -> SessionKind {
    if openapp_env::configured("WAYLAND_DISPLAY") {
        SessionKind::Wayland
    } else {
        SessionKind::X11
    }
}

#[cfg_attr(debug_assertions, inline(never))]
fn ensure_settings() {
    if SETTINGS.with(|s| s.borrow().is_some()) {
        return;
    }
    let get = |key| command_output("gsettings", &["get", "org.gnome.desktop.interface", key]);
    let settings = Settings {
        gtk_theme: std::env::var("GTK_THEME")
            .ok()
            .filter(|theme| scheme_from_portal(None, theme))
            .or_else(|| get("gtk-theme"))
            .or_else(|| std::env::var("GTK_THEME").ok())
            .unwrap_or_default(),
        high_contrast: command_output(
            "gsettings",
            &["get", "org.gnome.desktop.a11y.interface", "high-contrast"],
        )
        .as_deref()
            == Some("true"),
        enable_animations: get("enable-animations").and_then(|v| v.parse().ok()),
        text_scale: get("text-scaling-factor").and_then(|v| v.parse().ok()),
        animation_duration_factor: command_output(
            "kreadconfig6",
            &[
                "--file",
                "kdeglobals",
                "--group",
                "KDE",
                "--key",
                "AnimationDurationFactor",
            ],
        )
        .and_then(|v| v.parse().ok()),
        ..Settings::default()
    };
    SETTINGS.with(|s| *s.borrow_mut() = Some(settings));
    if let Some(connection) = bus::session() {
        SETTINGS.with(|s| {
            let mut settings = s.borrow_mut();
            let settings = settings.as_mut().unwrap();
            for key in ["color-scheme", "contrast", "reduced-motion"] {
                if let Some(value) = read_portal(&connection, key) {
                    settings.portal.insert(key.into(), value);
                }
            }
        });
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.portal.Desktop")
            .unwrap()
            .interface("org.freedesktop.portal.Settings")
            .unwrap()
            .member("SettingChanged")
            .unwrap()
            .build();
        let subscription = bus::subscribe_signal(
            &connection,
            rule.into(),
            |message| {
                let (namespace, key, value) = message
                    .body()
                    .deserialize::<(String, String, OwnedValue)>()
                    .ok()?;
                if !namespace.starts_with("org.kde.kdeglobals.Colors:")
                    && !matches!(
                        namespace.as_str(),
                        APPEARANCE
                            | "org.gnome.desktop.interface"
                            | "org.gnome.desktop.a11y.interface"
                            | "org.kde.kdeglobals.KDE"
                    )
                {
                    return None;
                }
                Some((namespace, key, value))
            },
            |(namespace, key, value)| apply_setting(namespace, key, value),
        );
        if let Ok(subscription) = subscription {
            SUBSCRIPTION.with(|s| *s.borrow_mut() = Some(subscription));
        }
    }
}

#[cfg_attr(debug_assertions, inline(never))]
fn apply_setting(namespace: String, key: String, value: OwnedValue) {
    if namespace.starts_with("org.kde.kdeglobals.Colors:") {
        FANOUT.with(|f| f.notify_palette(read_palette()));
        return;
    }
    let changes = SETTINGS.with(|s| {
        let mut s = s.borrow_mut();
        let settings = s.as_mut()?;
        let before = snapshot_from_settings(settings, session_kind());
        let dark_before = scheme_from_portal(
            settings.portal.get("color-scheme").copied(),
            &settings.gtk_theme,
        );
        match (namespace.as_str(), key.as_str()) {
            (APPEARANCE, "color-scheme" | "contrast" | "reduced-motion") => {
                settings.portal.insert(key, u32::try_from(&value).ok()?);
            }
            ("org.gnome.desktop.interface", "gtk-theme") => {
                settings.gtk_theme = String::try_from(value).ok()?
            }
            ("org.gnome.desktop.interface", "enable-animations") => {
                settings.enable_animations = Some(bool::try_from(&value).ok()?)
            }
            ("org.gnome.desktop.interface", "text-scaling-factor") => {
                settings.text_scale = Some(f64::try_from(&value).ok()? as f32)
            }
            ("org.gnome.desktop.a11y.interface", "high-contrast") => {
                settings.high_contrast = bool::try_from(&value).ok()?
            }
            ("org.kde.kdeglobals.KDE", "AnimationDurationFactor") => {
                settings.animation_duration_factor = Some(f64::try_from(&value).ok()? as f32)
            }
            _ => return None,
        }
        let after = snapshot_from_settings(settings, session_kind());
        let dark_after = scheme_from_portal(
            settings.portal.get("color-scheme").copied(),
            &settings.gtk_theme,
        );
        Some((before, after, dark_before, dark_after))
    });
    if let Some((before, after, dark_before, dark_after)) = changes {
        if dark_before != dark_after || before.increase_contrast != after.increase_contrast {
            FANOUT.with(|f| f.notify_palette(read_palette()));
            PENDING_THEME.with(|s| s.set(Some(dark_after)));
        }
        if before != after {
            let observers = OBSERVERS.with(|s| s.borrow().clone());
            for callback in observers {
                callback(after);
            }
        }
    }
}

/// Install the shared portal reader and retained system-theme signals.
#[cfg_attr(debug_assertions, inline(never))]
pub fn register_appearance_observer_hook() {
    ensure_settings();
    platform_bridge::register_system_appearance_reader_hook(Box::new(read_is_dark));
    platform_bridge::register_system_palette_reader(Box::new(read_palette));
    platform_bridge::register_appearance_observer_hook(Box::new(|signal| {
        signal.set(read_palette());
        FANOUT.with(|f| f.retain(signal));
    }));
    PENDING_THEME.with(|s| s.set(Some(read_is_dark())));
}

/// Desktop contrast palette. GTK HighContrast uses solid poles and a high-contrast
/// selection; explicit app themes retain their own roles.
#[cfg_attr(debug_assertions, inline(never))]
pub fn read_palette() -> openapp_style::Theme {
    let dark = read_is_dark();
    let mut theme = if dark {
        openapp_style::Theme::dark()
    } else {
        openapp_style::Theme::light()
    };
    let contrast = SETTINGS.with(|settings| {
        settings.borrow().as_ref().is_some_and(|settings| {
            snapshot_from_settings(settings, session_kind()).increase_contrast
        })
    });
    if contrast {
        use openapp_style::palette;
        let background = if dark {
            palette::NEUTRAL_TEXT_BLACK
        } else {
            palette::NEUTRAL_SURFACE_WHITE
        };
        let foreground = if dark {
            palette::NEUTRAL_SURFACE_WHITE
        } else {
            palette::NEUTRAL_TEXT_BLACK
        };
        theme.background = background;
        theme.surface = background;
        theme.secondary = background;
        theme.on_background = foreground;
        theme.on_background_muted = foreground;
        theme.on_secondary = foreground;
        theme.primary = if dark {
            palette::HIGH_CONTRAST_PRIMARY_DARK
        } else {
            palette::HIGH_CONTRAST_PRIMARY_LIGHT
        };
        theme.on_primary = background;
        theme.selection = theme.primary;
        theme.on_selection = background;
    }
    if contrast
        && std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .split(':')
            .any(|desktop| desktop.eq_ignore_ascii_case("KDE"))
    {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".config"))
            });
        if let Some(path) = config.map(|root| root.join("kdeglobals")) {
            if std::fs::metadata(&path).is_ok_and(|metadata| metadata.len() <= 256 * 1024) {
                if let Ok(contents) = std::fs::read_to_string(path) {
                    apply_kde_palette(&mut theme, &contents);
                }
            }
        }
    }
    theme
}

fn apply_kde_palette(theme: &mut openapp_style::Theme, input: &str) {
    let mut group = "";
    let mut colors = std::collections::HashMap::new();
    for line in input.lines().map(str::trim) {
        if line.starts_with('[') && line.ends_with(']') {
            group = &line[1..line.len() - 1];
        } else if let Some((key, value)) = line.split_once('=') {
            let parts: Vec<_> = value
                .split(',')
                .map(str::trim)
                .map(str::parse::<u8>)
                .collect();
            if let [Ok(r), Ok(g), Ok(b)] = parts.as_slice() {
                colors.insert((group, key.trim()), openapp_paint::Color::rgb(*r, *g, *b));
            }
        }
    }
    let pair = |group,
                background,
                foreground,
                fill: &mut openapp_paint::Color,
                ink: &mut openapp_paint::Color| {
        if let (Some(bg), Some(fg)) = (
            colors.get(&(group, background)),
            colors.get(&(group, foreground)),
        ) {
            if fg.contrast_against(*bg) >= 4.5 {
                *fill = *bg;
                *ink = *fg;
            }
        }
    };
    pair(
        "Colors:Window",
        "BackgroundNormal",
        "ForegroundNormal",
        &mut theme.background,
        &mut theme.on_background,
    );
    pair(
        "Colors:View",
        "BackgroundNormal",
        "ForegroundNormal",
        &mut theme.surface,
        &mut theme.on_secondary,
    );
    theme.secondary = theme.surface;
    if let Some(ink) = colors.get(&("Colors:Window", "ForegroundInactive")) {
        if ink.contrast_against(theme.background) >= 4.5 {
            theme.on_background_muted = *ink;
        }
    }
    pair(
        "Colors:Selection",
        "BackgroundNormal",
        "ForegroundNormal",
        &mut theme.selection,
        &mut theme.on_selection,
    );
    theme.primary = theme.selection;
    theme.on_primary = theme.on_selection;
}

/// Current Linux dark preference, with GTK fallback.
#[cfg_attr(debug_assertions, inline(never))]
pub fn read_is_dark() -> bool {
    ensure_settings();
    SETTINGS.with(|s| {
        s.borrow().as_ref().is_some_and(|settings| {
            scheme_from_portal(
                settings.portal.get("color-scheme").copied(),
                &settings.gtk_theme,
            )
        })
    })
}

/// Current accessibility preferences from the same captured settings.
#[cfg_attr(debug_assertions, inline(never))]
pub fn read_accessibility() -> AccessibilityPreferencesSnapshot {
    ensure_settings();
    SETTINGS.with(|s| snapshot_from_settings(s.borrow().as_ref().unwrap(), session_kind()))
}

/// Retain a main-thread accessibility observer, sharing the portal subscription.
#[cfg_attr(debug_assertions, inline(never))]
pub fn install_accessibility_observer(callback: Observer) {
    ensure_settings();
    OBSERVERS.with(|s| s.borrow_mut().push(std::rc::Rc::new(callback)));
}

/// Take a changed theme for application to every native CSD window.
#[cfg_attr(debug_assertions, inline(never))]
pub fn take_pending_theme() -> Option<bool> {
    PENDING_THEME.with(Cell::take)
}

/// Release accessibility callbacks without disturbing appearance subscribers.
#[cfg_attr(debug_assertions, inline(never))]
pub fn uninstall_accessibility_observers() {
    OBSERVERS.with(|s| s.borrow_mut().clear());
}

/// Stop portal delivery and release retained UI observers at loop exit.
#[cfg_attr(debug_assertions, inline(never))]
pub fn uninstall_observers() {
    SUBSCRIPTION.with(|s| s.borrow_mut().take());
    OBSERVERS.with(|s| s.borrow_mut().clear());
    FANOUT.with(ThemeFanout::clear);
    SETTINGS.with(|s| s.borrow_mut().take());
    PENDING_THEME.with(|s| s.set(None));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preferences_follow_portal_then_desktop_without_double_scale() {
        assert!(scheme_from_portal(Some(1), "Adwaita"));
        assert!(scheme_from_portal(Some(2), "Adwaita-dark"));
        assert!(scheme_from_portal(Some(0), "Adwaita:dark"));
        let mut s = Settings {
            gtk_theme: "HighContrast".into(),
            enable_animations: Some(false),
            text_scale: Some(1.5),
            ..Settings::default()
        };
        let p = snapshot_from_settings(&s, SessionKind::Wayland);
        assert!(p.increase_contrast && p.reduce_motion);
        assert_eq!(p.text_scale, 1.5);
        assert_eq!(snapshot_from_settings(&s, SessionKind::X11).text_scale, 1.0);
        s.portal.insert("contrast".into(), 0);
        s.portal.insert("reduced-motion".into(), 0);
        assert!(snapshot_from_settings(&s, SessionKind::Wayland).increase_contrast);
        assert!(snapshot_from_settings(&s, SessionKind::Wayland).reduce_motion);
        s.gtk_theme.clear();
        s.enable_animations = Some(true);
        s.portal.insert("contrast".into(), 1);
        s.portal.insert("reduced-motion".into(), 1);
        let p = snapshot_from_settings(&s, SessionKind::Wayland);
        assert!(p.increase_contrast && p.reduce_motion);
        s.text_scale = Some(f32::NAN);
        assert_eq!(
            snapshot_from_settings(&s, SessionKind::Wayland).text_scale,
            1.0
        );
    }
    #[test]
    fn kde_color_groups_update_palette_and_reject_unreadable_pairs() {
        let mut theme = openapp_style::Theme::light();
        apply_kde_palette(&mut theme, "[Colors:Window]\nBackgroundNormal=0,0,0\nForegroundNormal=255,255,255\nForegroundInactive=255,255,255\n[Colors:Selection]\nBackgroundNormal=255,255,0\nForegroundNormal=0,0,0\n");
        assert_eq!(theme.background, openapp_paint::Color::rgb(0, 0, 0));
        assert_eq!(
            theme.on_background,
            openapp_paint::Color::rgb(255, 255, 255)
        );
        assert_eq!(theme.selection, openapp_paint::Color::rgb(255, 255, 0));
        apply_kde_palette(
            &mut theme,
            "[Colors:Window]\nBackgroundNormal=4,4,4\nForegroundNormal=4,4,4\n",
        );
        assert_eq!(theme.background, openapp_paint::Color::rgb(0, 0, 0));
    }
}
