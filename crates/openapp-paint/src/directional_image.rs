//! Directional image drawing in an unchanged destination box.
use crate::{Image, Painter};

type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

/// Draw `image` into `dest`, horizontally mirrored about `dest`'s own center
/// when `mirror` is `true`: `save` → `translate(2·mid, 0)` → `scale(-1, 1)` →
/// `draw_image` → `restore`, where `mid` is the box center, so each painted
/// pixel `cx` maps to `2·mid − cx` (Painter `scale` rustdoc: "Negative scales
/// mirror"). The box stays put (hit geometry unchanged); only its content
/// reflects. Glyph icons (`crate::glyph_icon`) draw through here.
pub fn draw_image_maybe_mirrored(
    painter: &mut dyn Painter,
    image: &Image,
    dest: Rect,
    mirror: bool,
) {
    if !mirror {
        painter.draw_image(image, dest);
        return;
    }
    let mid = dest.origin.x + dest.size.width * 0.5;
    painter.save();
    painter.translate(2.0 * mid, 0.0);
    painter.scale(-1.0, 1.0); // horizontal mirror about x = mid
    painter.draw_image(image, dest);
    painter.restore();
}
