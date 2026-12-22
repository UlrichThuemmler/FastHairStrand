// Source: MeshInspector, src/render/shaders/lines.wgsl (MIT, same author).
// Copied for FastHairStrand; comments are kept in the original German so that later
// fixes stay easy to transfer. Changes against the original are marked with `FHS:`.

// FHS: `vs_normals` (Normalen-Anzeige) entfernt.
// Farbige Linien-Overlays. Eigener Vertex-Buffer mit Farbe pro Vertex.

struct Camera {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    light: vec4<f32>,
    modes: vec4<u32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    // Leicht zur Kamera gezogen, damit der Linienfuß nicht in der Fläche versinkt.
    let to_eye = camera.eye.xyz - in.position;
    out.clip = camera.view_proj * vec4<f32>(in.position + to_eye * 0.001, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return in.color;
}
