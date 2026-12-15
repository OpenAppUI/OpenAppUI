//! An external X11 client observes the real, persistent selection owner.
#![cfg(target_os = "linux")]

use openapp_platform::Clipboard;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use x11rb::protocol::xproto::ConnectionExt;

#[test]
fn external_clipboard_text_html_and_owner_lifetime() {
    if !openapp_env::env_flag("OPENAPP_CLIPBOARD_CHILD", openapp_env::Default::Off) {
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/with_headless_x11.sh");
        assert!(Command::new("bash")
            .arg(script)
            .arg(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "external_clipboard_text_html_and_owner_lifetime",
                "--nocapture"
            ])
            .env("OPENAPP_CLIPBOARD_CHILD", "1")
            .status()
            .unwrap()
            .success());
        return;
    }
    Clipboard::write_transfer("plain Grüß", Some("<b>Grüß</b>")).unwrap();
    assert!(Clipboard::has_text());
    assert!(Clipboard::has_html());
    let read = |mime: &str| {
        let output = Command::new("xclip")
            .args(["-selection", "clipboard", "-o", "-t", mime])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "external xclip: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    assert_eq!(read("UTF8_STRING"), "plain Grüß");
    assert_eq!(read("text/html"), "<b>Grüß</b>");
    // Each public API call drops its temporary backend box. The selection
    // remains because the arboard owner is retained independently in TLS.
    assert_eq!(Clipboard::get_text().as_deref(), Some("plain Grüß"));
    assert_eq!(Clipboard::get_html().as_deref(), Some("<b>Grüß</b>"));
    let (connection, _) = x11rb::connect(None).unwrap();
    let selection = connection
        .intern_atom(false, b"CLIPBOARD")
        .unwrap()
        .reply()
        .unwrap()
        .atom;
    let previous_owner = connection
        .get_selection_owner(selection)
        .unwrap()
        .reply()
        .unwrap()
        .owner;
    let mut writer = Command::new("xclip")
        .args(["-selection", "clipboard", "-i", "-t", "UTF8_STRING"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    writer
        .stdin
        .take()
        .unwrap()
        .write_all("external 日本語".as_bytes())
        .unwrap();
    assert!(writer.wait().unwrap().success());
    // xclip's default mode forks. Its parent exiting does not mean the child
    // has acquired CLIPBOARD yet; wait for that X11 protocol boundary before
    // checking the new owner's advertised formats and payload.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let owner = connection
            .get_selection_owner(selection)
            .unwrap()
            .reply()
            .unwrap()
            .owner;
        if owner != x11rb::NONE && owner != previous_owner {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "external xclip did not acquire the selection"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(Clipboard::has_text());
    // Availability uses a bounded asynchronous format probe. Ownership has
    // changed, but the published format snapshot may still be within its TTL.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Clipboard::has_html() {
        assert!(
            Instant::now() < deadline,
            "text-only owner retained HTML capability"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(Clipboard::get_text().as_deref(), Some("external 日本語"));
    Clipboard::set_text("replace").unwrap();
    assert!(!Clipboard::has_html());
    assert_eq!(read("UTF8_STRING"), "replace");
}
