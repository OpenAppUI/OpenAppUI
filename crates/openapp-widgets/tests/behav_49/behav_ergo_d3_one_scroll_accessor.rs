//! One name for the scroll accessor: every widget and handle that hands out
//! its scroll controller calls the accessor `controller()`.

use openapp_text::GapBuffer;
use openapp_widgets::CodeAreaHandle;

/// Source presence (AP#15): no production `fn scroll_controller(` door is left
/// in the widgets crate (`*_for_test` probes excepted).
#[test]
fn no_widget_or_handle_names_its_scroll_accessor_scroll_controller() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut offenders = Vec::new();
    let mut stack = vec![src];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read src dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).expect("read source");
                let lexed = xtask::walk::lex(&text).expect("source lexes");
                for (n, line) in lexed.code().split('\n').enumerate() {
                    if line.contains("fn scroll_controller(") {
                        offenders.push(format!("{}:{}", path.display(), n + 1));
                    }
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "the scroll accessor is `controller()`; found: {}",
        offenders.join(", ")
    );
}

#[test]
fn the_code_area_handle_hands_out_its_controller_before_mount() {
    openapp_test_worker::on_main(|| {
        let handle: CodeAreaHandle<GapBuffer> = CodeAreaHandle::new();
        let controller = handle.controller();
        assert_eq!(
            controller.offset_signal().peek(),
            handle.controller().offset_signal().peek(),
            "the same controller, before any editor exists"
        );
    });
}
