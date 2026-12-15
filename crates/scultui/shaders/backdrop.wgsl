struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> Out {
    let x = f32((i & 1u) << 2u) - 1.0;
    let y = f32((i & 2u) << 1u) - 1.0;
    return Out(vec4<f32>(x, y, 0.9999, 1.0), vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5));
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let center = vec2<f32>(0.5, 0.44);
    let d = length((in.uv - center) * vec2<f32>(1.1, 1.0));
    let top = vec3<f32>(0.095, 0.115, 0.155);
    let bottom = vec3<f32>(0.048, 0.056, 0.075);
    let grad = mix(top, bottom, smoothstep(0.0, 1.05, in.uv.y));
    let vig = grad * (1.0 - 0.28 * smoothstep(0.25, 1.15, d));
    return vec4<f32>(vig, 1.0);
}
