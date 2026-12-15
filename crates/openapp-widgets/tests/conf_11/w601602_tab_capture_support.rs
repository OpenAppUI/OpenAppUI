//! Additive eight-frame TabPanel population; same producer for G1 and G2.
use openapp_geo::{Insets, LayoutDirection, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable, Styled, WidgetApp};
use openapp_widgets::Accessible as _;
use std::{fs, io::Write, path::Path, time::Duration};
type Harness = HeadlessHarness<WidgetApp>;
const SIZE: Size = Size {
    width: 460.0,
    height: 240.0,
};
fn exclusive(path: &Path, bytes: &[u8]) {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
}
fn save(root: &Path, state: &str, h: &mut Harness, observation: &str) {
    let (width, height) = h.physical_size();
    let bytes = h.framebuffer_rgba();
    assert_eq!(bytes.len(), width as usize * height as usize * 4);
    exclusive(&root.join(format!("tab-{state}.rgba")), &bytes);
    exclusive(
        &root.join(format!("tab-{state}.txt")),
        format!("width={width}\nheight={height}\nformat=RGBA8888\n{observation}\n").as_bytes(),
    );
}
fn capture(root: &Path, dark: bool, direction: LayoutDirection) {
    let selected = Signal::new(0u8);
    let value = selected.clone();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            openapp_widgets::column()
                .width(SIZE.width)
                .height(SIZE.height)
                .padding(Insets::uniform(24.0))
                .child(
                    openapp_widgets::tab_panel(value)
                        .tab(0u8, "First", openapp_widgets::text("First body content"))
                        .tab(
                            1u8,
                            "Second target",
                            openapp_widgets::text("Second body selected"),
                        )
                        .tab(2u8, "Third", openapp_widgets::text("Third body content"))
                        .accessibility_label("capture-tabs")
                        .width(380.0)
                        .height(170.0),
                ),
        )
    })
    .theme(Signal::new(if dark {
        Theme::dark()
    } else {
        Theme::light()
    }));
    let mut h = Harness::new(app, SIZE);
    let window = h.app().primary_window();
    h.app_mut().set_layout_direction(window, direction);
    let start = h.now();
    {
        let __w606_frame_count: u64 = 6;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(h.now(), start);
    let owner = h
        .find(openapp_platform::query::Query::label("capture-tabs"))
        .unique_ax()
        .expect("real TabPanel AX owner")
        .widget_id()
        .unwrap();
    let bounds = h
        .widget_bounds(owner)
        .expect("live native owner allocation");
    assert!(
        bounds.origin.x >= 24.0
            && bounds.origin.y >= 24.0
            && bounds.size.width > 0.0
            && bounds.size.height > 0.0,
        "actual offset panel: {bounds:?}"
    );
    let (target, items) = {
        let rt = h.app().runtime(window).unwrap();
        let arena = rt.arena();
        let widget = arena.get(owner).unwrap();
        assert!((widget as &dyn std::any::Any).is::<openapp_widgets::TabPanel<u8>>());
        let committed = rt.bounds_for_test_support().get(owner).unwrap();
        // This producer deliberately has no transforms, scroll or sticky.
        // Verify its native/committed origin premise; AX item rects are the
        // actual owner-local header geometry in both historical/current APIs.
        assert_eq!(
            (bounds.origin.x, bounds.origin.y),
            (committed.origin.x, committed.origin.y)
        );
        let items = widget
            .accessibility_items()
            .expect("live tab header collection");
        assert_eq!(items.total, 3);
        assert_eq!(items.items.len(), 3);
        for item in &items.items {
            let r = item.rect.expect("every tab has actual header geometry");
            assert!(r[2] > 0.0 && r[3] > 0.0);
            assert_eq!(item.node.role, openapp_a11y::AxRole::Tab);
        }
        let matches = items
            .items
            .iter()
            .filter(|item| item.node.name.as_deref() == Some("Second target"))
            .collect::<Vec<_>>();
        assert_eq!(matches.len(), 1);
        let r = matches[0].rect.unwrap();
        (
            Rect::new(bounds.origin.x + r[0], bounds.origin.y + r[1], r[2], r[3]),
            format!("{:?}", items),
        )
    };
    let mut click = target.origin;
    click.x += target.size.width * 0.5;
    click.y += target.size.height * 0.5;
    assert!(bounds.contains(click));
    let hit = h.hit_chain(click);
    assert!(
        hit.iter().any(|entry| entry.widget == owner),
        "actual header must hit its owner: {hit:?}"
    );
    // Nonempty bar observation comes from real framebuffer variation inside
    // the target header, independently of its AX geometry and hit result.
    let (w, hgt) = h.physical_size();
    assert_eq!((w, hgt), (SIZE.width as u32, SIZE.height as u32));
    let rest = h.framebuffer_rgba();
    let mut first = None;
    let mut varying = false;
    for y in
        target.origin.y.ceil() as usize..(target.origin.y + target.size.height).floor() as usize
    {
        for x in
            target.origin.x.ceil() as usize..(target.origin.x + target.size.width).floor() as usize
        {
            assert!(x < w as usize && y < hgt as usize);
            let i = (y * w as usize + x) * 4;
            let px = &rest[i..i + 4];
            if let Some(old) = first {
                if old != px {
                    varying = true;
                }
            } else {
                first = Some(px);
            }
        }
    }
    assert!(
        varying,
        "actual target header must contain visible label/chrome ink"
    );
    assert_eq!(selected.peek(), 0);
    let observation=format!("window={window:?}\ndirection={direction:?}\nowner={owner:?}\nbounds={bounds:?}\ntarget={target:?}\nclick={click:?}\nitems={items}\nheader_nonempty_ink=true\nheader_hit_owner=true");
    save(
        root,
        "rest",
        &mut h,
        &format!("{observation}\nselected=0\nclock_advance_ms=0"),
    );
    let _ = h.click_at(click);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        selected.peek(),
        1,
        "actual Second target header click must select its bound value"
    );
    let elapsed = Duration::from_millis(500);
    let _ = h.advance(elapsed);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(h.now().duration_since(start), elapsed);
    assert_eq!(selected.peek(), 1);
    assert!(
        rest != h.framebuffer_rgba(),
        "real click must change visible active tab/body"
    );
    save(
        root,
        "driven",
        &mut h,
        &format!("{observation}\nselected=1\nclock_advance_ms=500\ninput=actual-header-click"),
    );
}
pub(crate) fn capture_if_requested() {
    let Some(output) = std::env::var_os("OPENAPP_W601602_TAB_CAPTURE_DIR") else {
        return;
    };
    let reference = std::env::var("OPENAPP_W601602_CAPTURE_REFERENCE").expect("explicit G1/G2");
    assert!(reference == "G1" || reference == "G2");
    let commit = std::env::var("OPENAPP_W601602_CAPTURE_COMMIT").expect("explicit source commit");
    assert!(commit.len() == 40 && commit.bytes().all(|c| c.is_ascii_hexdigit()));
    if reference == "G1" {
        assert_eq!(commit, "a2fb21aa532e4ee352846587cae29fcee0a8448b");
    }
    let output = std::path::PathBuf::from(output);
    fs::create_dir_all(&output).unwrap();
    exclusive(
        &output.join("producer.rs"),
        include_bytes!("w601602_tab_capture_support.rs"),
    );
    exclusive(&output.join("provenance.txt"),format!("population=tabpanel-offset\nreference={reference}\ncommit={commit}\ng0=missing\nframes=8\nstates=rest,header-click-driven\n").as_bytes());
    for dark in [false, true] {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let root = output.join(format!(
                "{}-{}",
                if dark { "dark" } else { "light" },
                if direction.is_rtl() { "rtl" } else { "ltr" }
            ));
            fs::create_dir_all(&root).unwrap();
            capture(&root, dark, direction);
        }
    }
}
