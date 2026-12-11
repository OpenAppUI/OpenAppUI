//! phase7.4 airtight p74h-03 — a URL query token / userinfo / fragment must
//! NEVER leak into the pub, widget-readable [`UrlImageState::Failed`].
//!
//! ROOT: the loader worker collapsed any transport `Err` via
//! `NetError::to_string()`, and `NetError::Display` embeds the raw `url::Url`
//! (carrying its query + fragment + userinfo) in the `InvalidUrl` arm and the
//! `file_scheme` `Io` message. That secret-bearing string was planted verbatim
//! into `Failed`, which a widget reads via [`url_image_state`]. The `net`
//! trace ring is structurally redacted (variant name only); this
//! widget-visible failure state was not — the contradiction this fixes.
//!
//! Band-aid-immune + production-symbol: asserts the SECRET is ABSENT from the
//! real widget-visible observable — `url_image_state(..)` resolving to
//! `UrlImageState::Failed(msg)` — for two independent leak paths (the native
//! `file://` `Io` arm and an injected-client `InvalidUrl`). A regression that
//! re-adds `NetError::Display` interpolation replants the secret and fails; the
//! test reimplements none of the loader's logic.
//!
//! AP#18 (`net_error_redacted`): restore `Err(e) => Err(e.to_string())` in the
//! worker `match` and both arms go RED (the secret reappears in `Failed`).

#[allow(unused_imports)]
use crate::loader_support;

use loader_support::{install_fake_client, on_main};
use openapp_net::NetError;
use openapp_paint::ImageSource;
use openapp_widgets::url_image_loader::{url_image_state, UrlImageState};

// Secrets that MUST NOT survive into widget-visible `Failed` state.
const FILE_TOKEN: &str = "SUPERSECRET"; // file:// query token
const FILE_FRAG: &str = "frag"; // file:// fragment
const HTTPS_USERINFO: &str = "s3cr3t"; // https userinfo password
const HTTPS_TOKEN: &str = "abc"; // https query token

#[test]
fn failed_state_never_carries_a_url_secret() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());

        // Arm B's injected client: every http(s) request fails with an
        // `InvalidUrl` whose payload carries userinfo + a query token. The
        // `file://` arm below resolves natively via net's `file_scheme` and
        // never touches this client, so one install serves both arms.
        let _calls = install_fake_client(|_req| {
            Err(NetError::InvalidUrl {
                url: format!("https://user:{HTTPS_USERINFO}@h/a?token={HTTPS_TOKEN}"),
                message: "hermetic".into(),
            })
        });

        // ── Arm A: file:// `Io` leak. A non-localhost host makes
        // `to_file_path` fail, so `file_scheme` builds an `Io` message that
        // embeds the whole `url::Url` (query + fragment). ──────────────────
        let file_src = ImageSource::Url(
            url::Url::parse(&format!(
                "file://cdnhost/avatar.png?token={FILE_TOKEN}#{FILE_FRAG}"
            ))
            .expect("file url parses"),
        );
        let _ = url_image_state(&file_src); // first touch: mint + kick

        // ── Arm B: https `InvalidUrl` leak via the injected client. ────────
        let https_src =
            ImageSource::Url(url::Url::parse("https://img.example/a.png").expect("https url"));
        let _ = url_image_state(&https_src);

        openapp_async::drain_main_thread_queue();

        match url_image_state(&file_src) {
            UrlImageState::Failed(msg) => {
                assert!(
                    !msg.contains(FILE_TOKEN),
                    "file:// Failed leaked the query token into widget-visible state: {msg:?}"
                );
                assert!(
                    !msg.contains(FILE_FRAG),
                    "file:// Failed leaked the fragment into widget-visible state: {msg:?}"
                );
            }
            other => panic!("expected Failed for the unresolvable file url, got {other:?}"),
        }

        match url_image_state(&https_src) {
            UrlImageState::Failed(msg) => {
                assert!(
                    !msg.contains(HTTPS_USERINFO),
                    "https Failed leaked the userinfo secret into widget-visible state: {msg:?}"
                );
                assert!(
                    !msg.contains(HTTPS_TOKEN),
                    "https Failed leaked the query token into widget-visible state: {msg:?}"
                );
            }
            other => panic!("expected Failed for the InvalidUrl client error, got {other:?}"),
        }
    });
}
