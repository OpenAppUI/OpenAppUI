#![cfg(feature = "widget-body")]
use crate::common::{event_log_probe::Probe, on_main};
use openapp_platform::{Key, Modifiers, WindowId};

fn focus_find(probe: &mut Probe) {
    let root = probe
        .0
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .root()
        .unwrap();
    probe
        .0
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_focus(Some(root));
    {
        let __w606_frame_h = &mut (probe.0);
        let __w606_frame_event = &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".into()),
            modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
            repeat: false,
        }
        .build();
        let _ = __w606_frame_h.dispatch_event(__w606_frame_event);
        __w606_frame_h.tick()
    };
}
#[test]
fn cmd_f_in_event_log_pane_opens_findbar() {
    on_main(|| {
        let mut probe = Probe::new();
        focus_find(&mut probe);
        let rt = probe.0.app().runtime(WindowId::MAIN).unwrap();
        let focused = rt.focus().focused().expect("Cmd+F focuses search");
        assert_eq!(
            rt.arena().get(focused.id()).unwrap().type_name(),
            "TextField"
        );
    });
}
#[test]
fn findbar_search_filters_event_log_to_matches() {
    on_main(|| {
        let mut probe = Probe::new();
        focus_find(&mut probe);
        probe.0.type_str("signal::set");
        {
            let __w606_frame_h = &mut (probe.0);
            let __w606_frame_count: u64 = 3;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        assert_eq!(probe.rows(), ["third signal::set β", "first signal::set α"]);
    });
}
