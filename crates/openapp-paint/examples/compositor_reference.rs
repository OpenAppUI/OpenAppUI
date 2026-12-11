//! Generate the P1 full-frame reference scene, trace and opaque fallback PNG.
use openapp_paint::{__private::compositor::*, BackdropMaterial, Color, CompositionIsolation};
use std::{error::Error, fs::File, io::BufWriter};

fn id(slot: u64) -> NodeId {
    NodeId {
        slot,
        generation: 1,
    }
}
fn rid(slot: u64) -> ResourceId {
    ResourceId {
        slot,
        generation: 1,
        device_generation: 1,
    }
}
fn text(value: &str, width: u32, height: u32, size: f32) -> Result<Raster, Box<dyn Error>> {
    use skia_safe::{textlayout::*, *};
    let info = ImageInfo::new(
        (width as i32, height as i32),
        ColorType::RGBA8888,
        AlphaType::Premul,
        ColorSpace::new_srgb(),
    );
    let mut surface = surfaces::raster(&info, None, None).ok_or("Skia raster allocation failed")?;
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    let mut fonts = FontCollection::new();
    fonts.set_default_font_manager(FontMgr::default(), None);
    let mut style = TextStyle::new();
    style
        .set_font_size(size)
        .set_color(skia_safe::Color::WHITE)
        .set_font_families(&["Helvetica"]);
    let mut paragraph_style = ParagraphStyle::new();
    paragraph_style.set_text_style(&style);
    let mut builder = ParagraphBuilder::new(&paragraph_style, fonts);
    builder.add_text(value);
    let mut paragraph = builder.build();
    paragraph.layout(width as f32);
    paragraph.paint(surface.canvas(), (0., 0.));
    let mut bytes = vec![0; width as usize * height as usize * 4];
    if !surface.read_pixels(&info, &mut bytes, width as usize * 4, (0, 0)) {
        return Err("Skia read failed".into());
    }
    let pixels: Vec<[u8; 4]> = bytes
        .chunks_exact(4)
        .map(|p| [p[0], p[1], p[2], p[3]])
        .collect();
    Ok(Raster::from_encoded_premultiplied(width, height, &pixels)?)
}
fn write(frame: &Frame, path: &str) -> Result<(), Box<dyn Error>> {
    let (width, height) = frame.size();
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&frame.rgba8())?;
    Ok(())
}
fn main() -> Result<(), Box<dyn Error>> {
    let output = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/tmp/openapp-p1-reference".into());
    let mut resources = Resources::new();
    resources.insert(rid(1), Raster::solid(1, 1, Color::rgb(18, 24, 39))?);
    resources.insert(rid(2), text("Metal-first composition", 560, 44, 30.)?);
    let mut viewport = Vec::new();
    for y in 0..200 {
        for x in 0..560 {
            let stripe = if (x / 28 + y / 28) % 2 == 0 { 32 } else { 0 };
            viewport.push([
                (35 + x / 4 + stripe) as u8,
                (80 + y / 2) as u8,
                (200 - x / 8) as u8,
                255,
            ]);
        }
    }
    resources.insert(
        rid(3),
        Raster::from_encoded_premultiplied(560, 200, &viewport)?,
    );
    resources.insert(
        rid(5),
        text(
            "Sharp foreground\nBackdrop from earlier viewport",
            380,
            70,
            21.,
        )?,
    );
    resources.insert(rid(7), Raster::solid(1, 1, Color::rgb(44, 59, 87))?);
    resources.insert(rid(8), text("Popup paints last", 230, 35, 20.)?);
    let background = Node::new(
        id(1),
        Shape::rect(0., 0., 640., 400.),
        NodeKind::Segment(rid(1)),
    );
    let title = Node::new(
        id(2),
        Shape::rect(36., 24., 560., 44.),
        NodeKind::Segment(rid(2)),
    );
    let viewport = Node::new(
        id(3),
        Shape::rect(40., 94., 560., 200.),
        NodeKind::Viewport(rid(3)),
    );
    let mut panel = Node::new(
        id(4),
        Shape::rect(74., 156., 440., 118.),
        NodeKind::Group(vec![id(5)]),
    );
    panel.shape.radius = 18.;
    panel.opacity = 0.85;
    panel.material = BackdropMaterial::new(
        5.,
        0.55,
        Color::rgba(20, 28, 45, 150),
        Color::rgb(35, 45, 65),
    );
    let foreground = Node::new(
        id(5),
        Shape::rect(100., 180., 380., 70.),
        NodeKind::Segment(rid(5)),
    );
    let mut popup = Node::new(
        id(6),
        Shape::rect(320., 282., 284., 66.),
        NodeKind::Group(vec![id(7), id(8)]),
    );
    popup.isolation = CompositionIsolation::Isolate;
    popup.shape.radius = 12.;
    let popup_background = Node::new(
        id(7),
        Shape::rect(320., 282., 284., 66.),
        NodeKind::Segment(rid(7)),
    );
    let popup_text = Node::new(
        id(8),
        Shape::rect(343., 300., 230., 35.),
        NodeKind::Segment(rid(8)),
    );
    let scene = Scene {
        width: 640,
        height: 400,
        scale: 1.,
        device_generation: 1,
        roots: vec![id(1), id(2), id(3), id(4), id(6)],
        nodes: vec![
            background,
            title,
            viewport,
            panel,
            foreground,
            popup,
            popup_background,
            popup_text,
        ],
    };
    let plan = plan(&scene, &resources)?;
    for event in plan.trace() {
        println!("{event:?}");
    }
    write(
        &execute(&plan, Default::default())?,
        &format!("{output}.png"),
    )?;
    write(
        &execute(
            &plan,
            ReferenceOptions {
                opaque_materials: true,
                ..Default::default()
            },
        )?,
        &format!("{output}-opaque.png"),
    )?;
    println!("Wrote {output}.png and {output}-opaque.png");
    Ok(())
}
