//! A private corporate-style CA is trusted only when present in the native store.
#![cfg(all(target_os = "linux", feature = "ureq"))]
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn native_ca_store_accepts_private_root_and_rejects_untrusted_peer() {
    if let Ok(url) = std::env::var("OPENAPP_TLS_CA_CHILD") {
        let result = openapp_net::ureq_client()
            .execute(&openapp_net::Request::get(url).timeout(Duration::from_secs(5)));
        if std::env::var("OPENAPP_TLS_CA_TRUST").as_deref() == Ok("yes") {
            assert_eq!(
                result.unwrap().status(),
                200,
                "private native root must verify"
            );
        } else {
            assert!(
                matches!(result, Err(openapp_net::NetError::Io { .. })),
                "untrusted peer must fail certificate verification: {result:?}"
            );
        }
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        let output = Command::new("openssl")
            .current_dir(directory.path())
            .args(args)
            .output()
            .expect("openssl prerequisite");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run(&[
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-keyout",
        "ca.key",
        "-out",
        "ca.pem",
        "-days",
        "1",
        "-subj",
        "/CN=OpenApp private test CA",
        "-addext",
        "basicConstraints=critical,CA:TRUE",
    ]);
    run(&[
        "req",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-keyout",
        "server.key",
        "-out",
        "server.csr",
        "-subj",
        "/CN=localhost",
    ]);
    std::fs::write(directory.path().join("extensions"), "subjectAltName=DNS:localhost\nbasicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n").unwrap();
    run(&[
        "x509",
        "-req",
        "-in",
        "server.csr",
        "-CA",
        "ca.pem",
        "-CAkey",
        "ca.key",
        "-CAcreateserial",
        "-out",
        "server.pem",
        "-days",
        "1",
        "-extfile",
        "extensions",
    ]);
    let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = socket.local_addr().unwrap();
    drop(socket);
    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let _server = Server(
        Command::new("openssl")
            .current_dir(directory.path())
            .args([
                "s_server",
                "-accept",
                &address.to_string(),
                "-cert",
                "server.pem",
                "-key",
                "server.key",
                "-www",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while std::net::TcpStream::connect(address).is_err() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    for trust in ["yes", "no"] {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "native_ca_store_accepts_private_root_and_rejects_untrusted_peer",
                "--nocapture",
            ])
            .env(
                "OPENAPP_TLS_CA_CHILD",
                format!("https://localhost:{}", address.port()),
            )
            .env("OPENAPP_TLS_CA_TRUST", trust)
            .env_remove("SSL_CERT_FILE")
            .env_remove("SSL_CERT_DIR");
        if trust == "yes" {
            command.env("SSL_CERT_FILE", directory.path().join("ca.pem"));
        }
        assert!(command.status().unwrap().success(), "trust={trust}");
    }
}
