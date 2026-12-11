//! Fontconfig rendering policy. Transparent/scaled paragraph surfaces keep grayscale AA.

#[cfg(target_os = "linux")]
use std::process::{Command, Stdio};
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

/// Host hinting preference, translated by the receiving renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontHinting {
    /// No hinting.
    None,
    /// Light hinting.
    Slight,
    /// Normal hinting.
    Normal,
    /// Full hinting.
    Full,
}
/// Font rendering settings supplied by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontRenderingPolicy {
    /// Whether the host requests antialiasing.
    pub antialias: bool,
    /// The host font hinting preference.
    pub hinting: FontHinting,
}

#[cfg(any(test, target_os = "linux"))]
fn parse(input: &str) -> FontRenderingPolicy {
    let mut lines = input.lines();
    let antialias = lines.next() != Some("False");
    let hinted = lines.next() != Some("False");
    let hinting = if !hinted {
        FontHinting::None
    } else {
        match lines.next() {
            Some("0") => FontHinting::None,
            Some("2") => FontHinting::Normal,
            Some("3") => FontHinting::Full,
            _ => FontHinting::Slight,
        }
    };
    FontRenderingPolicy { antialias, hinting }
}
#[cfg(target_os = "linux")]
fn read() -> FontRenderingPolicy {
    let defaults = parse("");
    let Ok(mut child) = Command::new("fc-match")
        .args([
            "-f",
            "%{antialias}\n%{hinting}\n%{hintstyle}\n%{rgba}\n",
            "sans-serif",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return defaults;
    };
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                return child
                    .wait_with_output()
                    .ok()
                    .and_then(|output| String::from_utf8(output.stdout).ok())
                    .map(|output| parse(&output))
                    .unwrap_or(defaults)
            }
            Ok(Some(_)) | Err(_) => return defaults,
            _ if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return defaults;
            }
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

/// The optional host font rendering policy; unsupported hosts retain renderer defaults.
pub fn font_rendering_policy() -> Option<FontRenderingPolicy> {
    #[cfg(target_os = "linux")]
    {
        static SETTINGS: std::sync::OnceLock<FontRenderingPolicy> = std::sync::OnceLock::new();
        Some(*SETTINGS.get_or_init(read))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fontconfig_mapping() {
        assert_eq!(
            parse("True\nTrue\n1\nrgb"),
            FontRenderingPolicy {
                antialias: true,
                hinting: FontHinting::Slight
            }
        );
        assert_eq!(
            parse("False\nFalse\n3"),
            FontRenderingPolicy {
                antialias: false,
                hinting: FontHinting::None
            }
        );
        assert_eq!(parse("True\nTrue\n3").hinting, FontHinting::Full);
        assert_eq!(parse("").hinting, FontHinting::Slight);
    }
}
