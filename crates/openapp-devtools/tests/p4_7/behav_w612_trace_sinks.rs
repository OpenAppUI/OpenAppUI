//! w6-12: the ring, disk writer and chained subscriber share one redacting view.
use openapp_trace::{FieldValue, Subscriber, Trace};
use std::sync::{Arc, Mutex};

struct Capture(Arc<Mutex<Vec<String>>>);
impl Subscriber for Capture {
    fn on_trace(&mut self, trace: Trace<'_>) {
        if let Trace::Event { fields, .. } | Trace::SpanEnter { fields, .. } = trace {
            self.0.lock().unwrap().push(format!("{fields:?}"));
        }
    }
}
struct Secret(&'static str);
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("password", &self.0)
            .finish()
    }
}

#[test]
fn sensitive_fields_never_reach_disk_or_a_chained_export() {
    crate::common::on_main(|| {
        let path = std::env::temp_dir().join(format!("w612-{}.jsonl", std::process::id()));
        let captured = Arc::new(Mutex::new(Vec::new()));
        let previous = openapp_trace::set_subscriber(Box::new(Capture(captured.clone())));
        let writer = openapp_devtools::install_chrome_json_file(&path);
        let secret = Secret("W612-DEBUG-CANARY");
        let fields = [
            ("PaSsWoRd", FieldValue::Str("W612-STRING-CANARY")),
            ("details", FieldValue::Debug(&secret)),
            ("ordinary", FieldValue::Str("visible control")),
            ("count", FieldValue::U64(17)),
        ];
        let id = openapp_trace::SpanId::synthetic(612);
        let mut ring = openapp_devtools::DevToolsSubscriber::new();
        for trace in [
            Trace::SpanEnter {
                id,
                parent: None,
                name: "w612::span",
                fields: &fields,
                wall_time_ns: 1000,
            },
            Trace::Event {
                parent: Some(id),
                name: "w612::event",
                fields: &fields,
                wall_time_ns: 2000,
            },
            Trace::SpanExit {
                id,
                duration_ns: 3000,
            },
        ] {
            ring.on_trace(trace);
            openapp_trace::__dispatch(trace);
        }
        drop(writer); // The real file handle joins and flushes the writer.
        drop(openapp_trace::clear_subscriber());
        if let Some(previous) = previous {
            drop(openapp_trace::set_subscriber(previous));
        }
        let disk = std::fs::read_to_string(&path).unwrap();
        let chained = captured.lock().unwrap().join("\n");
        let retained = ring
            .records()
            .map(|r| format!("{:?}", r.fields))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::remove_file(path).unwrap();
        assert_eq!(
            disk.lines().count(),
            2,
            "both instant and completed span are written"
        );
        assert_eq!(
            captured.lock().unwrap().len(),
            2,
            "composition retains both records"
        );
        let mut failures = Vec::new();
        for (sink, output) in [
            ("ring", retained),
            ("disk", disk),
            ("chained export", chained),
        ] {
            for secret in ["W612-STRING-CANARY", "W612-DEBUG-CANARY"] {
                if output.contains(secret) {
                    failures.push(format!("{sink} leaked {secret}"));
                }
            }
            assert!(
                output.contains("visible control"),
                "{sink} retains ordinary text"
            );
            assert!(output.contains("17"), "{sink} retains numeric fields");
            if !output.contains("<redacted>") {
                failures.push(format!("{sink} lacks the rendering redaction marker"));
            }
        }
        assert!(failures.is_empty(), "w6-12: {}", failures.join("; "));
    });
}

#[test]
fn chrome_value_serialization_accepts_only_a_redacted_value() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/inner/chrome_json.rs"),
    )
    .unwrap();
    let ast = syn::parse_file(&src).unwrap();
    let function = ast
        .items
        .iter()
        .find_map(|i| match i {
            syn::Item::Fn(f) if f.sig.ident == "render_field_value" => Some(f),
            _ => None,
        })
        .expect("canonical value renderer exists");
    let syn::FnArg::Typed(arg) = function.sig.inputs.first().unwrap() else {
        panic!("value argument")
    };
    let syn::Type::Reference(reference) = &*arg.ty else {
        panic!("borrowed redacted value")
    };
    let syn::Type::Path(path) = &*reference.elem else {
        panic!("redacted value type")
    };
    assert_eq!(
        path.path.segments.last().unwrap().ident,
        "RedactedFieldValue",
        "w6-12: the sink must not serialize a raw FieldValue"
    );
}

#[test]
fn debug_is_captured_once_and_ordinary_renderings_keep_their_shape() {
    crate::common::on_main(|| {
        struct Counted(std::cell::Cell<usize>);
        impl std::fmt::Debug for Counted {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.set(self.0.get() + 1);
                f.write_str("(1, 2, 3)")
            }
        }
        let path = std::env::temp_dir().join(format!("w612-debug-{}.jsonl", std::process::id()));
        let captured = Arc::new(Mutex::new(Vec::new()));
        let previous = openapp_trace::set_subscriber(Box::new(Capture(captured.clone())));
        let writer = openapp_devtools::install_chrome_json_file(&path);
        let counted = Counted(std::cell::Cell::new(0));
        let fields = [("tuple", FieldValue::Debug(&counted))];
        openapp_trace::__dispatch(Trace::Event {
            parent: None,
            name: "w612::ordinary",
            fields: &fields,
            wall_time_ns: 1000,
        });
        drop(writer);
        drop(openapp_trace::clear_subscriber());
        if let Some(previous) = previous {
            drop(openapp_trace::set_subscriber(previous));
        }
        let disk = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(
            counted.0.get(),
            1,
            "user Debug runs once before both sinks receive its captured rendering"
        );
        assert!(
            disk.contains("\"tuple\":\"(1, 2, 3)\""),
            "disk keeps the original rendering: {disk}"
        );
        assert!(
            captured.lock().unwrap()[0].contains("Debug((1, 2, 3))"),
            "forwarding preserves the Debug variant without reformatting it as a string"
        );
    });
}
