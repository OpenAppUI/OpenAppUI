use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

pub type Call = (String, String, HashMap<String, OwnedValue>);
pub struct Chooser {
    pub calls: Arc<Mutex<Vec<Call>>>,
    pub delay: Duration,
}

#[zbus::interface(name = "org.freedesktop.portal.FileChooser")]
impl Chooser {
    #[zbus(property)]
    fn version(&self) -> u32 {
        4
    }
    fn open_file(
        &self,
        parent: String,
        title: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] connection: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> OwnedObjectPath {
        self.respond(parent, title, options, connection, header)
    }
    fn save_file(
        &self,
        parent: String,
        title: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] connection: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> OwnedObjectPath {
        self.respond(parent, title, options, connection, header)
    }
}

impl Chooser {
    fn respond(
        &self,
        parent: String,
        title: String,
        options: HashMap<String, OwnedValue>,
        connection: &zbus::Connection,
        header: zbus::message::Header<'_>,
    ) -> OwnedObjectPath {
        let token = <&str>::try_from(options.get("handle_token").unwrap()).unwrap();
        let sender = header
            .sender()
            .unwrap()
            .as_str()
            .trim_start_matches(':')
            .replace('.', "_");
        let path: OwnedObjectPath =
            format!("/org/freedesktop/portal/desktop/request/{sender}/{token}")
                .try_into()
                .unwrap();
        let mut calls = self.calls.lock().unwrap();
        let cancelled = calls.len() == 1;
        calls.push((parent, title, options));
        drop(calls);
        let connection = zbus::blocking::Connection::from(connection.clone());
        let response_path = path.clone();
        let delay = self.delay;
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            let results = HashMap::from([(
                "uris",
                Value::new(vec!["file:///tmp/OpenApp%20chosen.json"])
                    .try_to_owned()
                    .unwrap(),
            )]);
            connection
                .emit_signal(
                    None::<&str>,
                    response_path.as_str(),
                    "org.freedesktop.portal.Request",
                    "Response",
                    &(if cancelled { 1u32 } else { 0u32 }, results),
                )
                .unwrap();
        });
        path
    }
}

pub fn start(delay: Duration) -> (zbus::blocking::Connection, Arc<Mutex<Vec<Call>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let connection = zbus::blocking::connection::Builder::session()
        .unwrap()
        .name("org.freedesktop.portal.Desktop")
        .unwrap()
        .serve_at(
            "/org/freedesktop/portal/desktop",
            Chooser {
                calls: calls.clone(),
                delay,
            },
        )
        .unwrap()
        .build()
        .unwrap();
    (connection, calls)
}
