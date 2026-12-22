// Source: MeshInspector, src/render/shaders/uv_space.wgsl (MIT, same author).
// Adapted for FastHairStrand: only the edge pass is left. Background, grid, fill and the
// id pass of the original are gone; document and grid are drawn by the UV work area.
//
// Mesh UVs as an overlay: the UV coordinate of a vertex is its position here, drawn as a
// line list over the polygon edge lists of the scene, in one colour, onto a transparent
// target.

struct UvView {
    // Clip = UV * xy + zw. The sign of y is part of the scale: the UV origin is top left,
    // v grows downwards.
    transform: vec4<f32>,
    // Line colour in gamma space, alpha not premultiplied.
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: UvView;

@vertex
fn vs_line(@location(2) uv: vec2<f32>) -> @builtin(position) vec4<f32> {
    return vec4<f32>(uv * view.transform.xy + view.transform.zw, 0.0, 1.0);
}

// The target is linear `Rgba8Unorm` and is composited by the UI in gamma space with
// premultiplied alpha, so the colour is written as it is, times its alpha.
@fragment
fn fs_line() -> @location(0) vec4<f32> {
    return vec4<f32>(view.color.rgb * view.color.a, view.color.a);
}
