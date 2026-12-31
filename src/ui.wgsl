struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) local: vec2f,
    @location(2) color: vec4f,
    @location(3) shape: vec4f,
    @location(4) @interpolate(flat) mode: u32,
    @location(5) @interpolate(flat) second: vec3f,
}

@group(0) @binding(0) var linear: sampler;
@group(0) @binding(1) var glyphs: texture_2d<f32>;
@group(0) @binding(2) var picture: texture_2d<f32>;
@group(0) @binding(3) var logo: texture_2d<f32>;
@group(0) @binding(4) var tiles: texture_2d<f32>;
@group(0) @binding(5) var backdrop: texture_2d<f32>;
@group(0) @binding(6) var bubble: texture_2d<f32>;
@group(0) @binding(7) var proofs: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32, @location(0) bounds: vec4f,
      @location(1) coords: vec4f, @location(2) tint: vec4f,
      @location(3) params: vec4f, @location(4) extra: vec4f) -> Vertex {
    let pt = array<vec2f, 6>(vec2f(0,0),vec2f(1,0),vec2f(0,1),vec2f(0,1),vec2f(1,0),vec2f(1,1))[i];
    let uv = coords.xy + coords.zw * pt;
    let rel = (pt - 0.5) * params.xy;
    let rotated = vec2f(rel.x*extra.y-rel.y*extra.z,rel.x*extra.z+rel.y*extra.y);
    return Vertex(vec4f(bounds.xy + rotated * bounds.zw, 0., 1.), uv,
        rel,tint,params,u32(extra.x),unpack4x8unorm(u32(extra.w)).zyx);
}

@fragment
fn fs(v:Vertex) -> @location(0) vec4f {
    var color = v.color;
    if v.mode == 1u {
        color.a *= textureSampleLevel(glyphs,linear,v.uv,0.).r;
    } else if v.mode == 2u {
        color = vec4f(textureSampleLevel(picture,linear,v.uv,0.).rgb,color.a);
    } else if v.mode == 5u {
        // Premultiplied source over the backdrop, which blends by alpha.
        let px = textureSampleLevel(picture,linear,v.uv,0.);
        color = vec4f(px.rgb/max(px.a,1./255.),px.a*color.a);
    } else if v.mode == 9u {
        let px = textureSampleLevel(bubble,linear,v.uv,0.);
        color = vec4f(px.rgb/max(px.a,1./255.),px.a);
    } else if v.mode == 3u {
        color = textureSampleLevel(logo,linear,v.uv,0.);
    } else if v.mode == 4u {
        color = vec4f(textureSampleLevel(tiles,linear,v.uv,0.).rgb,1.);
    } else if v.mode == 6u {
        color = vec4f(textureSampleLevel(backdrop,linear,v.uv,0.).rgb,1.);
    } else if v.mode == 10u {
        let px = textureSampleLevel(proofs,linear,v.uv,0.);
        color = vec4f(px.rgb/max(px.a,1./255.),px.a*color.a);
    } else if v.mode == 12u {
        // The alpha of these has no meaning.
        color = vec4f(textureSampleLevel(proofs,linear,v.uv,0.).rgb,color.a);
    } else if v.mode == 11u {
        let hue = atan2(v.local.x,-v.local.y)/6.2831853+vec3f(1.,.6666667,.3333333);
        color = vec4f(mix(vec3f(1.),clamp(abs(fract(hue)*6.-3.)-1.,vec3f(0.),vec3f(1.)),.82),color.a);
    } else if v.mode == 13u {
        // Every pixel of the picture is a square of its own. There are none
        // beyond its edges.
        let size = vec2f(textureDimensions(picture));
        let at = v.uv*size;
        if all(at >= vec2f(0.)) && all(at < size) {
            color = vec4f(textureLoad(picture,vec2i(at),0).rgb,color.a);
        }
    } else if v.mode == 7u {
        color = vec4f(mix(color.rgb,v.second,(v.uv.x+v.uv.y)*0.5),color.a);
    }
    if v.mode == 8u {
        // The quad reaches `blur` beyond the shape on every side.
        let blur = v.shape.w;
        let half = 0.5*v.shape.xy - blur;
        let radius = min(v.shape.z, min(half.x, half.y));
        let d = abs(v.local) - half + radius;
        let edge = length(max(d, vec2f(0.))) + min(max(d.x,d.y),0.) - radius;
        let fade = 1. - smoothstep(-blur, blur, edge);
        color.a *= fade*fade;
    } else if v.shape.z > 0. || v.shape.w > 0. {
        let radius = v.shape.z;
        let d = abs(v.local) - 0.5*v.shape.xy + radius;
        let edge = length(max(d, vec2f(0.))) + min(max(d.x,d.y),0.) - radius;
        var a = clamp(0.5 - edge,0.,1.);
        if v.shape.w > 0. { a *= clamp(0.5+edge+v.shape.w,0.,1.); }
        color.a *= a;
    }
    return color;
}
