struct Vertex { @builtin(position) position: vec4f }
@vertex fn fullscreen(@builtin(vertex_index) index: u32) -> Vertex {
    let positions = array(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
    return Vertex(vec4f(positions[index], 0, 1));
}
@group(0) @binding(0) var source: texture_2d<f32>;
fn decode(v: vec3f) -> vec3f {
    return select(pow((v + 0.055) / 1.055, vec3f(2.4)), v / 12.92, v <= vec3f(0.04045));
}
@fragment fn composite(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let encoded = textureLoad(source, vec2i(position.xy), 0);
    if encoded.a == 0 { return vec4f(0); }
    return vec4f(decode(encoded.rgb / encoded.a) * encoded.a, encoded.a);
}
@fragment fn present(@builtin(position) position: vec4f) -> @location(0) vec4f {
    return textureLoad(source, vec2i(position.xy), 0);
}
