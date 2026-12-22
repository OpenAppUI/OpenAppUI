//! Which address the bundled transport asks for, and what it does with a
//! redirect answer to a request it must not silently repeat.
//!
//! - An address `url::Url` accepts reaches the server, percent-encoded, whatever
//!   characters it was typed with.
//! - A 307 / 308 answer to a POST, PUT, PATCH or DELETE is a completed exchange:
//!   the caller gets the status and its `Location`.
//! - A 303 answer to a POST is still followed as a GET, inside the redirect limit.
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openapp_net::{fetch_blocking, Method, Request};

/// Answers each connection with the next canned reply and keeps the request
/// lines. The thread ends when the replies run out or the test's process does.
struct Server {
    addr: SocketAddr,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn answering(replies: Vec<String>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local address");
        let lines = Arc::new(Mutex::new(Vec::new()));
        let seen = lines.clone();
        std::thread::spawn(move || {
            for reply in replies {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                if let Some(line) = request_line(&mut stream) {
                    seen.lock().unwrap().push(line);
                }
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        Self { addr, lines }
    }

    fn url(&self, rest: &str) -> String {
        format!("http://{}{rest}", self.addr)
    }

    fn lines(&self) -> Vec<String> {
        self.lines.lock().unwrap().clone()
    }
}

/// Reads one whole request (head and declared body) and returns its first line.
fn request_line(stream: &mut TcpStream) -> Option<String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let n = stream.read(&mut chunk).ok()?;
        bytes.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let expected = head
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .and_then(|(_, value)| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if body.len() >= expected {
                return head.lines().next().map(str::to_owned);
            }
        }
        if n == 0 {
            return None;
        }
    }
}

fn ok() -> String {
    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\nok".into()
}

fn redirect(status: u16) -> String {
    format!(
        "HTTP/1.1 {status} Elsewhere\r\nLocation: /elsewhere?a=1\r\nConnection: close\r\n\
         Content-Length: 0\r\n\r\n"
    )
}

#[test]
fn an_address_with_characters_a_url_must_escape_is_fetched() {
    let cases = [
        ("/my file.txt", "/my%20file.txt"),
        ("/s?q=two words", "/s?q=two%20words"),
        ("/s?q=münchen", "/s?q=m%C3%BCnchen"),
        ("/s?q=\"x\"", "/s?q=%22x%22"),
        ("/a%20b?c=%26", "/a%20b?c=%26"),
    ];
    for (typed, sent) in cases {
        let server = Server::answering(vec![ok()]);
        let response = fetch_blocking(&Request::get(server.url(typed)))
            .unwrap_or_else(|error| panic!("{typed} was not fetched: {error}"));
        assert_eq!(response.status(), 200);
        assert_eq!(server.lines(), [format!("GET {sent} HTTP/1.1")], "{typed}");
    }
}

#[test]
fn a_redirect_that_would_resend_a_body_is_returned_to_the_caller() {
    for method in [Method::Post, Method::Put, Method::Patch, Method::Delete] {
        for status in [307, 308] {
            let server = Server::answering(vec![redirect(status)]);
            let request = Request::new(method, server.url("/form")).body("x=1");
            let response = fetch_blocking(&request)
                .unwrap_or_else(|error| panic!("{method:?} answered {status}: {error}"));
            assert_eq!(response.status(), status);
            assert_eq!(response.header("location"), Some("/elsewhere?a=1"));
            assert_eq!(server.lines().len(), 1, "nothing was sent a second time");
        }
    }
}

#[test]
fn a_see_other_answer_to_a_post_is_followed_as_a_get_within_the_limit() {
    let server = Server::answering(vec![redirect(303), redirect(302), ok()]);
    let request = Request::post(server.url("/form"))
        .header("content-type", "application/json")
        .body("{}")
        .redirect_limit(2);
    let response = fetch_blocking(&request).expect("both redirects are followed");
    assert_eq!((response.status(), response.body()), (200, &b"ok"[..]));
    assert_eq!(
        server.lines(),
        [
            "POST /form HTTP/1.1",
            "GET /elsewhere?a=1 HTTP/1.1",
            "GET /elsewhere?a=1 HTTP/1.1"
        ]
    );

    let server = Server::answering(vec![redirect(303), redirect(302), ok()]);
    let request = Request::post(server.url("/form"))
        .body("x")
        .redirect_limit(1);
    let response = fetch_blocking(&request).expect("the limit ends in an answer");
    assert_eq!(response.status(), 302);
    assert_eq!(server.lines().len(), 2);
}
