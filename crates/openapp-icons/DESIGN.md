# openapp-icons — DESIGN

The in-house OpenApp icon set. One glyph per `OpenIcon` variant, authored as a
raw SVG string literal in the variant's category module
(`src/text_format.rs`, `src/navigation.rs`, `src/objects.rs`,
`src/ui_chrome.rs`, `src/media_misc.rs`). Glyph authors fill string literals
in their ONE file and never touch shared files.

## DESIGN GRAMMAR (the non-negotiables every glyph obeys)

- Canvas: 24x24 viewBox, 1px safe margin on every side (ink lives inside 1..23).
- Stroke: 2px, round caps, round joins, NO fills except deliberate solid variants (e.g. star-filled) which use fill with no stroke.
- Color: stroke="currentColor" (and fill="currentColor" for filled variants) — NEVER a hard-coded hex. Verify against the v0.1 SVG walker in crates/openapp-paint/src/icon.rs: it handles flat solid paints only (no gradients, no patterns, no clip-paths, no masks) and applies .tint() as a full mask; usvg resolves currentColor to black untinted.
- Corner radius on rectangles: 2 (matching the framework 4px control radius at half scale).
- Optical corrections beat geometric centering (a play triangle sits ~1px right of center; heavy tops get lifted).
- 16px legibility is the bar: prefer path coordinates on the pixel grid or half-pixel for strokes; avoid detail that turns to mush at 16px.
- Standard metaphors only — an icon nobody has to learn. When in doubt, draw what macOS/VS Code/Figma users already recognize.

## Validated against the real walker (`crates/openapp-paint/src/icon.rs`, v0.1)

These were read straight out of the shipped render walker
(`Icon::render_to_canvas` → `walk_group` → `draw_path` → `resolved_color`)
and constrain what a glyph may rely on:

1. **Caps and joins are NOT forwarded (yet).** `draw_path` sets only the
   Skia paint style and `stroke.width()`; `stroke-linecap` / `stroke-linejoin`
   never reach the Skia paint, so strokes currently render with Skia's
   defaults: **butt caps and miter joins**. Author `stroke-linecap="round"
   stroke-linejoin="round"` anyway (the grammar demands it and a future
   walker will honor it), but do NOT let legibility depend on cap shape —
   an open stroke end must still read correctly if the cap is square-cut.
   Where a rounded terminal is structural (e.g. grip dots), use a small
   solid circle instead of a zero-length round-capped stroke: a zero-length
   stroke draws NOTHING under butt caps.
2. **`fill-rule` is not forwarded.** The rebuilt `skia_safe::Path` uses
   Skia's default winding rule. Avoid `evenodd`-dependent constructions
   (e.g. self-intersecting cutouts); punch holes with explicit geometry and
   opposite winding, or avoid holes.
3. **Only flat solid paints render.** `resolved_color` returns `None` for
   gradients and patterns when untinted — such geometry silently disappears.
   No gradients, no patterns, ever.
4. **`clip-path` and `mask` are v0.1 deferrals** — the walker draws the
   geometry UNCLIPPED. Never use them.
5. **`currentColor` resolves to black at parse time** (usvg resolves it with
   no CSS context), so an untinted glyph renders black. Theme color arrives
   via `openapp_paint::Icon::tint(color)`, which replaces EVERY fill/stroke
   paint with the tint (the SVG becomes an alpha mask); each paint's own
   `fill-opacity`/`stroke-opacity` still modulates the mask's alpha.
6. **`stroke-dasharray` is not forwarded** — a dashed stroke renders solid.
   Don't author dashes.
7. **Shapes are fine; text and images are not.** usvg normalizes `<rect>`,
   `<circle>`, `<ellipse>`, `<line>`, `<polyline>`, `<polygon>` to paths, so
   they render. `<text>` and `<image>` nodes are skipped entirely (the text
   stack is disabled at the dependency level) — a text/image-only document is
   rejected as `IconError::Empty` at parse.
8. **An all-placeholder or geometry-free SVG fails construction.**
   `Icon::from_svg_str` returns `Err(IconError::Parse)` for the empty string
   and `Err(IconError::Empty)` for a document with no renderable path — which
   is why `openapp_icons::shared_icon()` treats a bad embedded glyph as a crate bug
   and panics naming the glyph.
9. **Group `transform` and `opacity` ARE honored** (canvas concat +
   save-layer alpha), and `visibility:hidden`/`collapse` paths are skipped.
   Prefer plain untransformed coordinates regardless — transforms hurt
   pixel-grid alignment at 16px.

## Authoring template

```svg
<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none"
     stroke="currentColor" stroke-width="2" stroke-linecap="round"
     stroke-linejoin="round"><path d="..."/></svg>
```

Solid variants (star-filled, record, ellipsis/grip dots) drop the stroke
attributes and use `fill="currentColor"` on the shape instead.

## Verifying a glyph (LOOK at the pixels)

Render the contact sheets and eyeball every cell at both sizes, both tints,
both backgrounds:

```sh
OPENAPP_ICONS_SHEET_DIR=/tmp/openapp-icon-sheets \
  cargo test -p openapp-icons --test contact_sheet
```

One composite PNG per glyph lands at `<dir>/<category>/<name>.png` — rows are
16px / 24px, columns are light-untinted, light-tinted, dark-untinted,
dark-tinted (see the generated `README.txt`). The automated floor is
`tests/behav_icons_render_nonempty.rs` (every authored glyph must parse and
put ink on the raster at 16 and 24); the merge gate is
`tests/redx_icons_complete.rs` (zero placeholders — deliberately RED until
the set is fully authored, per house policy: red witnesses live on the phase
branch).
