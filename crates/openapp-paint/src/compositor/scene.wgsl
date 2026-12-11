struct Vertex { @builtin(position) position: vec4f }
@vertex fn fullscreen(@builtin(vertex_index) index:u32)->Vertex {
    let p=array(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));return Vertex(vec4f(p[index],0,1));
}
// source_rect / mask_rect: the window region (x, y, w, h) a span's or a mask's
// texture covers; the textures are that size and are read at window - origin.
struct Params { inverse0:vec4f, inverse1:vec4f, rect:vec4f, flags:vec4f, source_rect:vec4f, mask_rect:vec4f }
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var mask:texture_2d<f32>;
@group(0) @binding(2) var source_sampler:sampler;
@group(0) @binding(3) var<uniform> params:Params;
fn encode(v:vec3f)->vec3f {return select(1.055*pow(v,vec3f(1/2.4))-0.055,12.92*v,v<=vec3f(0.0031308));}
// Layers hold premultiplied sRGB-encoded values and blend in that space, like Skia.
fn encode_premul(p:vec4f)->vec4f {if p.a<=0 {return vec4f(0);} return vec4f(encode(clamp(p.rgb/p.a,vec3f(0),vec3f(1)))*p.a,p.a);}
@fragment fn compose(@builtin(position) p:vec4f)->@location(0) vec4f {
    if params.flags.x==1 {
        let local=vec2f(dot(params.inverse0.xyz,vec3f(p.xy,1)),dot(params.inverse1.xyz,vec3f(p.xy,1)));
        let uv=(local-params.rect.xy)/params.rect.zw;
        if any(uv<vec2f(0)) || any(uv>=vec2f(1)) {return vec4f(0);}
        let m=vec2i(p.xy)-vec2i(params.mask_rect.xy);
        if any(m<vec2i(0)) || any(m>=vec2i(params.mask_rect.zw)) {return vec4f(0);}
        // A viewport renders linear light; it joins the encoded frame encoded.
        return encode_premul(textureSampleLevel(source,source_sampler,uv,0))*textureLoad(mask,m,0).a;
    }
    let l=vec2i(p.xy)-vec2i(params.source_rect.xy);
    if any(l<vec2i(0)) || any(l>=vec2i(params.source_rect.zw)) {return vec4f(0);}
    let color=textureLoad(source,l,0);
    if params.flags.x==0 {return color;}
    return color*params.flags.y;
}
// A scissored solid fill: the base layer's clear within the damaged region.
@fragment fn solid(@builtin(position) p:vec4f)->@location(0) vec4f { return params.inverse0; }
