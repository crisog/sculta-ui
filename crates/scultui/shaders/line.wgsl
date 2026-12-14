struct Camera {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    mode_flags: vec4<u32>,
}

@group(0) @binding(0) var<uniform> cam: Camera;

struct In {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
}

struct Out {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
}

@vertex
fn vs(in: In) -> Out {
    var clip = cam.view_proj * vec4<f32>(in.pos, 1.0);
    // Constant relative depth bias works identically across all scales (far/near = 2000).
    clip.z = clip.z - 0.000045 * clip.w;
    return Out(clip, in.color);
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return in.color;
}
