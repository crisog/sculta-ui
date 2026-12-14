const MODE_WIREFRAME: u32 = 2u;
const MODE_XRAY: u32 = 3u;

struct Camera {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    /// `x = RenderMode id (0=Shaded, 1=ShadedEdges, 2=Wireframe, 3=XRay)`
    mode_flags: vec4<u32>,
}

@group(0) @binding(0) var<uniform> cam: Camera;

struct In {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) pbr: vec4<f32>,
}

struct Out {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) pbr: vec4<f32>,
}

@vertex
fn vs(in: In) -> Out {
    var out: Out;
    out.clip_pos = cam.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.normal = in.normal;
    out.color = in.color;
    out.pbr = in.pbr;
    return out;
}

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs(in: Out, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    var n = normalize(in.normal);
    if !front {
        n = -n;
    }
    let v = normalize(cam.eye.xyz - in.world_pos);
    let ndotv = max(dot(n, v), 0.001);

    let mode = cam.mode_flags.x;
    let base = in.color.rgb;
    let metallic = clamp(in.pbr.x, 0.0, 1.0);
    let roughness = clamp(in.pbr.y, 0.08, 0.96);
    let emissive = in.pbr.w;

    // 3-point CAD studio lighting (Z-up)
    let key_dir = normalize(vec3<f32>(0.52, -0.62, 0.88));
    let fill_dir = normalize(vec3<f32>(-0.78, 0.42, 0.38));
    let rim_dir = normalize(vec3<f32>(-0.22, 0.84, 0.56));

    let key_col = vec3<f32>(1.32, 1.26, 1.18);
    let fill_col = vec3<f32>(0.42, 0.52, 0.68);
    let rim_col = vec3<f32>(0.64, 0.78, 0.96);

    let f0 = mix(vec3<f32>(0.045), base, metallic);
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - ndotv, 4.2);
    let spec_pow = mix(112.0, 12.0, roughness * roughness);
    let spec_norm = (spec_pow + 8.0) / 26.0;

    let kd = base * (1.0 - metallic * 0.68);

    let nl_key = max(dot(n, key_dir), 0.0);
    let h_key = normalize(key_dir + v);
    let spec_key = pow(max(dot(n, h_key), 0.0), spec_pow) * spec_norm * 0.28;

    let nl_fill = max(dot(n, fill_dir), 0.0);
    let h_fill = normalize(fill_dir + v);
    let spec_fill = pow(max(dot(n, h_fill), 0.0), spec_pow * 0.5) * spec_norm * 0.12;

    let refl = reflect(-v, n);
    let studio_band = smoothstep(0.15, 0.72, refl.z) * metallic * (1.0 - roughness * 0.65);
    let rim_term = pow(1.0 - ndotv, 2.5) * max(dot(n, rim_dir) * 0.5 + 0.5, 0.0);

    let hemi = n.z * 0.5 + 0.5;
    let amb_sky = vec3<f32>(0.28, 0.33, 0.42);
    let amb_gnd = vec3<f32>(0.10, 0.11, 0.14);
    let ambient = mix(amb_gnd, amb_sky, hemi) * mix(base, base * 0.78 + vec3<f32>(0.14), metallic);

    var lit = ambient
        + (kd * nl_key + fresnel * spec_key) * key_col
        + (kd * nl_fill + fresnel * spec_fill) * fill_col
        + fresnel * rim_term * rim_col * 0.60
        + fresnel * studio_band * vec3<f32>(0.32, 0.36, 0.44)
        + base * emissive;

    var alpha = in.color.a;
    if mode == MODE_XRAY {
        let xf = pow(1.0 - ndotv, 1.8);
        lit = mix(lit * 0.7, vec3<f32>(0.32, 0.76, 0.98), xf * 0.55);
        alpha = clamp(0.18 + 0.58 * xf, 0.18, 0.82);
    } else if mode == MODE_WIREFRAME {
        lit = lit * 0.35;
        alpha = 0.14;
    }

    let mapped = aces_tonemap(lit);
    let srgb = pow(mapped, vec3<f32>(1.0 / 2.2));
    return vec4<f32>(srgb, alpha);
}
