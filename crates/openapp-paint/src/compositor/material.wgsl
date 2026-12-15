// flags.x: the parent is transparent (a group root); flags.y: no mask (no root-material coverage).
// mask_rect: the window region the mask texture covers. chain: the window region
// the blur chain covers; the horizontal and vertical passes run in chain space.
// snapshot: the window region the parent snapshot covers.
struct Parameters { settings: vec4<f32>, tint: vec4<f32>, flags: vec4<f32>, mask_rect: vec4<f32>, chain: vec4<f32>, snapshot: vec4<f32> }
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var parent: texture_2d<f32>;
@group(0) @binding(2) var mask: texture_2d<f32>;
@group(0) @binding(3) var<uniform> p: Parameters;
// Layers and the snapshot hold premultiplied sRGB-encoded values (they blend in
// that space, like Skia); the blur chain works in linear light.
fn decode(v: vec3<f32>) -> vec3<f32> { return select(pow((v + 0.055) / 1.055, vec3(2.4)), v / 12.92, v <= vec3(0.04045)); }
fn encode(v: vec3<f32>) -> vec3<f32> { return select(1.055 * pow(v, vec3(1. / 2.4)) - 0.055, 12.92 * v, v <= vec3(0.0031308)); }
fn decode_premul(p: vec4<f32>) -> vec4<f32> { if p.a <= 0. { return vec4(0.); } return vec4(decode(clamp(p.rgb / p.a, vec3(0.), vec3(1.))) * p.a, p.a); }
fn encode_premul(p: vec4<f32>) -> vec4<f32> { if p.a <= 0. { return vec4(0.); } return vec4(encode(clamp(p.rgb / p.a, vec3(0.), vec3(1.))) * p.a, p.a); }
@vertex fn fullscreen(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let positions = array(vec2(-1., -1.), vec2(3., -1.), vec2(-1., 3.));
    return vec4(positions[i], 0., 1.);
}
@fragment fn effect(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let xy = vec2<i32>(position.xy);
    let mode = p.settings.w;
    if mode < 2. {
        // The horizontal pass reads the snapshot at chain + xy - snapshot;
        // the vertical pass reads the chain-sized horizontal target at xy.
        let base = select(xy, xy + vec2<i32>(p.chain.xy) - vec2<i32>(p.snapshot.xy), mode < 0.5);
        let sigma = p.settings.x;
        // The horizontal pass decodes the encoded snapshot; the vertical pass reads linear.
        let horizontal = mode < 0.5;
        if sigma <= 0. { let raw = textureLoad(source, base, 0); return select(raw, decode_premul(raw), horizontal); }
        let radius = i32(ceil(3. * sigma));
        let size = vec2<i32>(textureDimensions(source));
        var sum = vec4(0.); var weight_sum = 0.;
        for (var i = -radius; i <= radius; i++) {
            let t = f32(i) / sigma;
            let weight = exp(-0.5 * t * t);
            weight_sum += weight;
            let offset = select(vec2(0, i), vec2(i, 0), mode < 0.5);
            let at = base + offset;
            if all(at >= vec2(0)) && all(at < size) {
                let raw = textureLoad(source, at, 0);
                sum += select(raw, decode_premul(raw), horizontal) * weight;
            }
        }
        return sum / weight_sum;
    }
    // The parent is the snapshot, read at xy - snapshot (transparent outside it).
    let s = xy - vec2<i32>(p.snapshot.xy);
    let in_snapshot = all(s >= vec2(0)) && all(s < vec2<i32>(p.snapshot.zw));
    let parent_value = select(vec4(0.), textureLoad(parent, clamp(s, vec2(0), max(vec2<i32>(p.snapshot.zw) - vec2(1), vec2(0))), 0), in_snapshot);
    // The apply pass works in linear light (its source is the blur chain) and
    // encodes its result; the group pass composes encoded values as they are.
    let apply = mode < 2.5;
    let old = select(select(parent_value, decode_premul(parent_value), apply), vec4(0.), p.flags.x > 0.5);
    let m = xy - vec2<i32>(p.mask_rect.xy);
    let in_mask = all(m >= vec2(0)) && all(m < vec2<i32>(p.mask_rect.zw));
    let masked = in_mask && textureLoad(mask, clamp(m, vec2(0), max(vec2<i32>(p.mask_rect.zw) - vec2(1), vec2(0))), 0).a >= 0.5;
    let coverage = select(select(0., 1., masked), 0., p.flags.y > 0.5);
    // The apply pass reads the chain-sized filtered target at xy - chain.
    let at = select(xy, xy - vec2<i32>(p.chain.xy), mode < 2.5);
    var value = textureLoad(source, at, 0);
    if mode < 2.5 {
        let luminance = dot(value.rgb, vec3(0.2126, 0.7152, 0.0722));
        value = vec4(clamp(vec3(luminance) + p.settings.y * (value.rgb - vec3(luminance)), vec3(0.), vec3(value.a)), value.a);
        value = p.tint + value * (1. - p.tint.a);
        return encode_premul(mix(old, value, coverage));
    }
    let opacity = p.settings.z;
    // Root-material pixels already contain the parent. Interpolate once there;
    // elsewhere use ordinary premultiplied source-over for group foreground.
    return value * opacity + old * (1. - opacity * mix(value.a, 1., coverage));
}
