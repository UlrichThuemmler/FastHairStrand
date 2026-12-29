// Hair shader for the meshes of the group PBR-Hair (spec 3D-5, 3D-6).
//
// Shading model: the approximation of the Marschner hair model that Brian Karis presented for
// Unreal ("Physically Based Hair Shading in Unreal", SIGGRAPH 2016). A hair fibre scatters
// light in three lobes around the cone of mirror directions of its tangent:
//   R    reflection at the surface: the white primary highlight, shifted towards the root
//   TT   transmission through the fibre: the glow of hair lit from behind, tinted once
//   TRT  one internal reflection: the secondary highlight, tinted twice, shifted to the tip
// plus a wrapped, diffuse-looking term that stands in for light scattered between hairs.
// Each lobe is a product of a longitudinal Gaussian M (along the fibre), an azimuthal
// function N (around it) and Fresnel / absorption terms; the fits below are the ones of the
// talk. There is no surface normal in this model: the tangent of the hair does everything.
//
// Lighting is the same as in `pbr.wgsl`: the three lights of the studio rig, the shadow map
// of the key light and the environment (prefiltered cube map, SH irradiance), all turned by
// `camera.light.x`. Group 0 to 2 are the bind groups of the PBR pass, group 3 holds the hair
// parameters and the three packed hair maps (`live_maps.rs`).
//
// Alpha: the coverage of the hair map becomes a sample mask of the 4x MSAA target (dithered
// alpha to coverage). Every sample has its own depth, so overlapping cards need no sorting
// and their mean coverage is kept at every distance. The dither of the plain frame is fixed;
// while the viewport stands still, further pictures with other dithers are averaged over it
// (`hair.modes.w`), and the grain turns into the coverage it stands for.

struct Camera {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    // x = rotation of light rig and environment around Y in radians
    light: vec4<f32>,
    // z = shadows on, w = SSAO on
    modes: vec4<u32>,
};

struct Lighting {
    sh: array<vec4<f32>, 9>,
    // x = number of cube map mips, y = exposure
    params: vec4<f32>,
    env_scale: vec4<f32>,
    shadow_view_proj: mat4x4<f32>,
    // x = world size of a shadow map texel, y = edge length of the shadow map
    shadow_params: vec4<f32>,
};

struct Hair {
    // x = scatter, y = specular, z = roughness, w = tangent (shift of the highlights)
    shading: vec4<f32>,
    // x = backlit, y = 1 for unlit, z = channel view (0 = shaded, see `HairView`),
    // w = sample of the progressive anti-aliasing (0 = the plain frame, see `refine.rs`)
    modes: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var ssao_tex: texture_2d<f32>;
@group(0) @binding(2) var ssao_sampler: sampler;
@group(2) @binding(0) var<uniform> lighting: Lighting;
@group(2) @binding(1) var env_specular: texture_cube<f32>;
@group(2) @binding(2) var env_sampler: sampler;
@group(2) @binding(3) var shadow_map: texture_depth_2d;
@group(3) @binding(0) var<uniform> hair: Hair;
// rgb = albedo (linear) x coverage, a = coverage
@group(3) @binding(1) var map_color: texture_2d<f32>;
// r = depth, g = root-tip, b = id, a = specular, all x coverage
@group(3) @binding(2) var map_data: texture_2d<f32>;
// rg = direction, encoded like the Direction channel, x coverage; a = coverage
@group(3) @binding(3) var map_flow: texture_2d<f32>;
@group(3) @binding(4) var map_sampler: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tangent: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tangent: vec4<f32>,
    // Constant per triangle: decorrelates the dither of cards that lie behind each other.
    @location(4) @interpolate(flat) seed: f32,
};

struct FsOut {
    @location(0) color: vec4<f32>,
    @builtin(sample_mask) mask: u32,
};

const PI: f32 = 3.14159265;
// Samples of the colour target (`MSAA_SAMPLES` in `render/mod.rs`).
const SAMPLES: f32 = 4.0;
// Tilt of the cuticle scales in radians; shifts R towards the root and TRT towards the tip.
const CUTICLE: f32 = 0.035;
// Sine shift of the highlights at `tangent` = 1 (about 20 degrees of the half angle).
const TANGENT_SCALE: f32 = 0.7;
// Optical thickness of hair per scene radius for the shadow of the key light: a few layers
// of cards dim the light, the head behind them blocks it.
const SHADOW_DENSITY: f32 = 45.0;
// The lights of the studio rig are accents next to the environment: on a surface their
// highlight is a small bright spot, but a fibre spreads the same light over a whole cone, and
// its highlight would be ten times dimmer and all but invisible on light hair. The lobes of
// the rig lights are raised by this factor so that the highlights can be judged; the
// environment and the scattering term are not.
const RIG_GAIN: f32 = 3.0;

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = camera.view_proj * vec4<f32>(in.position, 1.0);
    out.world_pos = in.position;
    out.normal = in.normal;
    out.uv = in.uv;
    out.tangent = in.tangent;
    out.seed = fract(sin(dot(in.position, vec3<f32>(12.9898, 78.233, 37.719))) * 43758.5453);
    // Progressive anti-aliasing: every further sample of a still picture dithers differently
    // (see the end of `fs_main`). Sample 0 is the plain frame and leaves the seed alone.
    if hair.modes.w > 0.5 {
        out.seed = fract(out.seed + hair.modes.w * 0.61803399);
    }
    return out;
}

fn rotate_y(v: vec3<f32>, angle: f32) -> vec3<f32> {
    let s = sin(angle);
    let c = cos(angle);
    return vec3<f32>(c * v.x + s * v.z, v.y, -s * v.x + c * v.z);
}

fn sh_irradiance(n: vec3<f32>) -> vec3<f32> {
    var e = lighting.sh[0].rgb * 0.282095;
    e += lighting.sh[1].rgb * (0.488603 * n.y);
    e += lighting.sh[2].rgb * (0.488603 * n.z);
    e += lighting.sh[3].rgb * (0.488603 * n.x);
    e += lighting.sh[4].rgb * (1.092548 * n.x * n.y);
    e += lighting.sh[5].rgb * (1.092548 * n.y * n.z);
    e += lighting.sh[6].rgb * (0.315392 * (3.0 * n.z * n.z - 1.0));
    e += lighting.sh[7].rgb * (1.092548 * n.x * n.z);
    e += lighting.sh[8].rgb * (0.546274 * (n.x * n.x - n.y * n.y));
    return max(e, vec3<f32>(0.0));
}

// Same curve as in `pbr.wgsl`, so that head and hair share one exposure.
fn tonemap_soft_clip(color: vec3<f32>) -> vec3<f32> {
    let knee = 0.9;
    let peak = max(color.r, max(color.g, color.b));
    if peak <= knee {
        return max(color, vec3<f32>(0.0));
    }
    let excess = peak - knee;
    let range = 1.0 - knee;
    let new_peak = knee + range * excess / (excess + range);
    return max(color, vec3<f32>(0.0)) * (new_peak / peak);
}

// A value that is meant to be seen as it is stored (0.5 = middle grey on the screen), for the
// sRGB target: the inverse of the encoding the target applies.
fn display_grey(value: vec3<f32>) -> vec3<f32> {
    let low = value / 12.92;
    let high = pow((value + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(high, low, value <= vec3<f32>(0.04045));
}

// --- Fibre scattering -------------------------------------------------------------------

// What the lobes need to know about the hair in this pixel.
struct Fibre {
    // Unit tangent pointing towards the root (the convention of the talk).
    b: vec3<f32>,
    v: vec3<f32>,
    // dot(b, v)
    sin_v: f32,
    base: vec3<f32>,
    // roughness squared
    rough2: f32,
    // Extra sine shift of all lobes: the tangent slider plus the variation per hair.
    shift: f32,
    // Scale of R: specular slider x specular map
    specular: f32,
    backlit: f32,
    scatter: f32,
};

// Longitudinal lobe: a normalised Gaussian of width `b`.
fn lobe_m(b: f32, theta: f32) -> f32 {
    let w = max(b, 1e-3);
    return exp(-0.5 * theta * theta / (w * w)) / (sqrt(2.0 * PI) * w);
}

// Fresnel reflectance of keratin (index 1.55), Schlick.
fn fresnel(cos_theta: f32) -> f32 {
    let f0 = 0.0465;
    return f0 + (1.0 - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

// Absorption after `exponent` lengths of the path through the fibre.
fn absorb(base: vec3<f32>, exponent: f32) -> vec3<f32> {
    return pow(max(base, vec3<f32>(1e-4)), vec3<f32>(exponent));
}

// R + TT + TRT for light from `l`. `area` widens the lobes for light that does not come
// from a point (the environment). The result times the irradiance of the light is the
// radiance towards the viewer; the cosine is part of the model.
fn hair_lobes(f: Fibre, l: vec3<f32>, area: f32) -> vec3<f32> {
    let v_dot_l = dot(f.v, l);
    let sin_l = clamp(dot(f.b, l), -1.0, 1.0);
    let sin_v = f.sin_v;
    // Half of the difference of the two inclinations.
    let cos_d = max(cos(0.5 * abs(asin(sin_v) - asin(sin_l))), 0.05);

    // Azimuth between light and viewer around the fibre.
    let lp = l - sin_l * f.b;
    let vp = f.v - sin_v * f.b;
    let cos_phi = dot(lp, vp) * inverseSqrt(dot(lp, lp) * dot(vp, vp) + 1e-4);
    let cos_half_phi = sqrt(clamp(0.5 + 0.5 * cos_phi, 0.0, 1.0));

    // Index of refraction as it acts in the plane across the fibre.
    let n_prime = 1.19 / cos_d + 0.36 * cos_d;
    let sum = sin_l + sin_v - f.shift;

    var s = vec3<f32>(0.0);

    // R: the width shrinks towards back scattering, the shift follows the azimuth.
    {
        let alpha = -2.0 * CUTICLE;
        let sa = sin(alpha);
        let ca = cos(alpha);
        let shift = 2.0 * sa * (ca * cos_half_phi * sqrt(max(1.0 - sin_v * sin_v, 0.0)) + sa * sin_v);
        let mp = lobe_m((area + f.rough2) * sqrt(2.0) * cos_half_phi, sum - shift);
        let np = 0.25 * cos_half_phi;
        let fp = fresnel(sqrt(clamp(0.5 + 0.5 * v_dot_l, 0.0, 1.0)));
        // Seen against the light the reflection belongs to the back light.
        let against = mix(1.0, f.backlit, clamp(-v_dot_l, 0.0, 1.0));
        s += vec3<f32>(mp * np * fp * f.specular * 2.0 * against);
    }

    // TT: narrow, strongly forward.
    {
        let mp = lobe_m(area + f.rough2 * 0.5, sum - CUTICLE);
        let a = 1.0 / n_prime;
        let h = cos_half_phi * (1.0 + a * (0.6 - 0.8 * cos_phi));
        let fr = fresnel(cos_d * sqrt(clamp(1.0 - h * h, 0.0, 1.0)));
        let fp = (1.0 - fr) * (1.0 - fr);
        let tp = absorb(f.base, 0.5 * sqrt(max(1.0 - h * h * a * a, 0.0)) / cos_d);
        let np = exp(-3.65 * cos_phi - 3.98);
        s += tp * (mp * np * fp * f.backlit * through_share(f.base));
    }

    // TRT: wide, around the viewer's side.
    {
        let mp = lobe_m(area + f.rough2 * 2.0, sum - 4.0 * CUTICLE);
        let fr = fresnel(cos_d * 0.5);
        let fp = (1.0 - fr) * (1.0 - fr) * fr;
        let tp = absorb(f.base, 0.8 / cos_d);
        let np = exp(17.0 * cos_phi - 16.78);
        s += tp * (mp * np * fp);
    }
    return max(s, vec3<f32>(0.0));
}

// How light the hair is, 0 = dark, 1 = light, from the linear luminance of its colour: dark
// below 0.03 (black, dark brown), light from 0.3 on (blonde, copper, grey).
fn lightness(base: vec3<f32>) -> f32 {
    return smoothstep(0.03, 0.3, dot(base, vec3<f32>(0.2126, 0.7152, 0.0722)));
}

// The colour of the light that hair scatters between its fibres. In light hair the light
// passes many fibres before it is absorbed and comes back lighter than a single fibre is: the
// square root of its colour (the rule of the talk). Dark hair absorbs the light within a
// fibre or two and sends back little more than its own colour (the power 0.85); with the
// square root dark brown would come out as ash blonde (3D-11).
fn scatter_color(base: vec3<f32>) -> vec3<f32> {
    let own = max(base, vec3<f32>(0.0));
    let w = lightness(base);
    return pow(own, vec3<f32>(0.85)) * (1.0 - w) + sqrt(own) * w;
}

// How much of the light that crossed a fibre (TT) is seen: all of it in light hair, where it
// is the glow of hair lit from behind; in dark hair the next fibre absorbs it, and what the
// lobe would add lies over the hair as a light veil (3D-11).
fn through_share(base: vec3<f32>) -> f32 {
    return 0.25 + 0.75 * lightness(base);
}

// Stand-in for multiple scattering: a wrapped diffuse term around the fibre, tinted more
// where less light arrives (`shadow` 0 = dark, 1 = open), because light that reaches a
// shadowed hair has passed through other hairs.
fn hair_scatter(f: Fibre, l: vec3<f32>, shadow: f32) -> vec3<f32> {
    let kajiya = 1.0 - abs(dot(f.b, l));
    let fake_n = normalize(f.v - f.b * f.sin_v + vec3<f32>(0.0, 1e-4, 0.0));
    let wrapped = clamp((dot(fake_n, l) + 1.0) * 0.25, 0.0, 1.0);
    let diffuse = mix(wrapped, kajiya, 0.33) * f.scatter / PI;
    let luma = max(dot(f.base, vec3<f32>(0.2126, 0.7152, 0.0722)), 1e-4);
    let tint = pow(max(f.base / luma, vec3<f32>(1e-4)), vec3<f32>(1.0 - shadow));
    return scatter_color(f.base) * tint * diffuse;
}

// --- Light and shadow -------------------------------------------------------------------

struct Light {
    dir: vec3<f32>,
    color: vec3<f32>,
};

// How much of the key light arrives: instead of a yes/no shadow test the distance the light
// has travelled behind the first occluder is turned into an absorption. A few layers of hair
// cards dim the light, the head blocks it. That keeps hair that is lit from behind glowing
// at its thin edges, which a hard shadow would switch off.
fn key_transmittance(world_pos: vec3<f32>, l: vec3<f32>) -> f32 {
    if camera.modes.z == 0u {
        return 1.0;
    }
    let texel_world = lighting.shadow_params.x;
    let size = lighting.shadow_params.y;
    // Step towards the light, so that a card does not shadow itself.
    let clip = lighting.shadow_view_proj * vec4<f32>(world_pos + l * texel_world * 3.0, 1.0);
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z >= 1.0 {
        return 1.0;
    }
    // The depth range of the shadow map spans the diameter of the scene (`key_light_matrix`).
    let diameter = texel_world * size;
    let density = SHADOW_DENSITY / (0.5 * diameter);
    let last = i32(size) - 1;
    let base = uv * size - vec2<f32>(0.5);
    var sum = 0.0;
    // 4 x 4 taps: hair casts a dithered shadow, the average turns the dots into a density.
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let offset = (vec2<f32>(f32(x), f32(y)) - vec2<f32>(1.5)) * 1.5;
            let at = clamp(vec2<i32>(floor(base + offset + vec2<f32>(0.5))), vec2<i32>(0), vec2<i32>(last));
            let occluder = textureLoad(shadow_map, at, 0);
            let behind = max(ndc.z - occluder, 0.0) * diameter;
            sum += exp(-behind * density);
        }
    }
    return sum / 16.0;
}

// Radiance of the environment from `dir`, blurred to the given roughness.
fn environment(dir: vec3<f32>, blur: f32) -> vec3<f32> {
    let mip = clamp(blur, 0.0, 1.0) * (lighting.params.x - 1.0);
    let rotated = rotate_y(dir, -camera.light.x);
    return textureSampleLevel(env_specular, env_sampler, rotated, mip).rgb * lighting.env_scale.rgb;
}

// Lights without a shadow map still must not shine through the head: light from behind the
// card's outer side fades out. `n_out` is the normal as modelled, pointing away from the head.
fn horizon(n_out: vec3<f32>, l: vec3<f32>) -> f32 {
    return smoothstep(-0.7, 0.15, dot(n_out, l));
}

// Interleaved gradient noise (Jimenez): even coverage of the dither levels across pixels.
fn gradient_noise(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fs_main(in: VsOut) -> FsOut {
    // All implicit-derivative samples first, in uniform control flow.
    let color_sample = textureSample(map_color, map_sampler, in.uv);
    let data_sample = textureSample(map_data, map_sampler, in.uv);
    let flow_sample = textureSample(map_flow, map_sampler, in.uv);

    // The maps are premultiplied: divide the coverage out to get the value of the hair.
    let coverage = clamp(color_sample.a, 0.0, 1.0);
    let inv = 1.0 / max(coverage, 1e-4);
    let base = clamp(color_sample.rgb * inv, vec3<f32>(0.0), vec3<f32>(1.0));
    let data = clamp(data_sample * inv, vec4<f32>(0.0), vec4<f32>(1.0));
    // Depth channel: 0.2 at the back layer, 1 in front. Id channel: 0.12 to 1.
    let layer = clamp((data.r - 0.2) / 0.8, 0.0, 1.0);
    let root_tip = data.g;
    let id = clamp((data.b - 0.12) / 0.88, 0.0, 1.0);
    let spec_map = data.a;

    let v = normalize(camera.eye.xyz - in.world_pos);
    let n_out = normalize(in.normal);
    // Cards are seen from both sides.
    let n_view = n_out * select(-1.0, 1.0, dot(n_out, v) >= 0.0);

    // Hair direction: the direction map gives it in the texture (x to the right, y down),
    // the tangent basis of the mesh carries it into the world. In this basis the bitangent
    // is dP/dv, and v runs down the texture.
    var t_mesh = in.tangent.xyz - n_out * dot(n_out, in.tangent.xyz);
    if dot(t_mesh, t_mesh) < 1e-8 {
        // A mesh without usable tangents: any direction in the surface.
        t_mesh = cross(n_out, vec3<f32>(0.0, 0.0, 1.0)) + cross(n_out, vec3<f32>(1.0, 0.0, 0.0)) * 0.01;
    }
    t_mesh = normalize(t_mesh);
    let b_mesh = cross(n_out, t_mesh) * select(-1.0, 1.0, in.tangent.w >= 0.0);
    let flow = flow_sample.rg * (1.0 / max(flow_sample.a, 1e-4));
    var d = vec2<f32>((flow.r * 255.0 - 128.0) / 127.0, (128.0 - flow.g * 255.0) / 127.0);
    if dot(d, d) < 0.01 {
        // No direction (crossing hairs average out): root at the top of the card.
        d = vec2<f32>(0.0, 1.0);
    }
    let along = normalize(t_mesh * d.x + b_mesh * d.y);

    // Variation per hair from the id map: each hair shifts and widens its highlight a
    // little differently, which breaks the band into strands.
    let jitter = id - 0.5;
    let roughness = clamp(hair.shading.z * (1.0 + 0.4 * jitter), 0.05, 1.0);

    var fibre: Fibre;
    fibre.b = -along;
    fibre.v = v;
    fibre.sin_v = clamp(dot(fibre.b, v), -1.0, 1.0);
    fibre.base = base;
    fibre.rough2 = roughness * roughness;
    fibre.shift = hair.shading.w * TANGENT_SCALE + jitter * 0.16;
    // A specular map of 0.5 leaves the slider as it is.
    fibre.specular = hair.shading.y * spec_map * 2.0;
    fibre.backlit = hair.modes.x;
    fibre.scatter = hair.shading.x;

    // Occlusion that the maps know about: roots are buried between other hair, lower layers
    // of the card lie under the upper ones.
    let root_occlusion = mix(0.3, 1.0, smoothstep(0.0, 0.3, root_tip));
    let layer_occlusion = mix(0.5, 1.0, layer);
    let ssao_uv = in.clip.xy / vec2<f32>(textureDimensions(ssao_tex));
    let ssao_sample = textureSampleLevel(ssao_tex, ssao_sampler, ssao_uv, 0.0).r;
    // Screen-space occlusion sees the cards as solid sheets: use it at half strength.
    let ssao = select(1.0, mix(1.0, ssao_sample, 0.5), camera.modes.w != 0u);
    let occlusion = root_occlusion * layer_occlusion;

    // The studio rig of `pbr.wgsl`.
    let yaw = camera.light.x;
    let key = Light(rotate_y(normalize(vec3<f32>(-0.6, 0.8, 0.7)), yaw), vec3<f32>(1.1));
    let fill = Light(rotate_y(normalize(vec3<f32>(0.8, 0.3, 0.4)), yaw), vec3<f32>(0.3));
    let rim = Light(rotate_y(normalize(vec3<f32>(0.2, 0.4, -0.9)), yaw), vec3<f32>(0.5));

    let key_light = key_transmittance(in.world_pos, key.dir);
    let direct_occlusion = mix(1.0, occlusion, 0.6);
    var color = (hair_lobes(fibre, key.dir, 0.0) * RIG_GAIN + hair_scatter(fibre, key.dir, key_light))
        * key.color * key_light * direct_occlusion;
    let fill_light = horizon(n_out, fill.dir);
    color += (hair_lobes(fibre, fill.dir, 0.0) * RIG_GAIN + hair_scatter(fibre, fill.dir, fill_light))
        * fill.color * fill_light * direct_occlusion;
    let rim_light = horizon(n_out, rim.dir);
    color += (hair_lobes(fibre, rim.dir, 0.0) * RIG_GAIN + hair_scatter(fibre, rim.dir, rim_light))
        * rim.color * rim_light * direct_occlusion;

    // Environment. The lobes are narrow along the fibre and wide around it, so they are
    // sampled where they are: on the cone of directions with the mirrored inclination, at a
    // few azimuths, from the blurred cube map. Weights are the integrals of the azimuthal
    // functions over the part of the circle a sample stands for.
    let vp = normalize(v - fibre.b * fibre.sin_v + vec3<f32>(0.0, 1e-4, 0.0));
    let side = cross(fibre.b, vp);
    let cos_v = sqrt(max(1.0 - fibre.sin_v * fibre.sin_v, 0.0));
    let env_occlusion = occlusion * ssao;
    // Along the fibre the lobes are as wide as the roughness says, around it much wider.
    let blur = clamp(0.25 + 0.6 * roughness, 0.0, 1.0);
    var ambient = vec3<f32>(0.0);
    {
        // R: 0.25 cos(phi / 2) integrates to 1; half of it lies within 60 degrees.
        let sin_l = clamp(fibre.shift - 2.0 * CUTICLE * cos_v - fibre.sin_v, -1.0, 1.0);
        let cos_l = sqrt(max(1.0 - sin_l * sin_l, 0.0));
        let l0 = cos_l * vp + sin_l * fibre.b;
        let l1 = cos_l * (-0.5 * vp + 0.8660254 * side) + sin_l * fibre.b;
        let l2 = cos_l * (-0.5 * vp - 0.8660254 * side) + sin_l * fibre.b;
        var r = environment(l0, blur) * (0.5 * fresnel(sqrt(clamp(0.5 + 0.5 * dot(v, l0), 0.0, 1.0))));
        r += environment(l1, blur) * (0.25 * fresnel(sqrt(clamp(0.5 + 0.5 * dot(v, l1), 0.0, 1.0)))
            * horizon(n_out, l1) * mix(1.0, fibre.backlit, clamp(-dot(v, l1), 0.0, 1.0)));
        r += environment(l2, blur) * (0.25 * fresnel(sqrt(clamp(0.5 + 0.5 * dot(v, l2), 0.0, 1.0)))
            * horizon(n_out, l2) * mix(1.0, fibre.backlit, clamp(-dot(v, l2), 0.0, 1.0)));
        // The sheen of the environment is doubled on light hair, where it would not be seen
        // otherwise; on dark hair it would lie over the colour as a grey veil, and is halved
        // (3D-11).
        ambient += r * (fibre.specular * (0.5 + 1.5 * lightness(base)));
    }
    {
        // TT: all of it arrives from straight behind the fibre (phi = pi).
        let sin_l = clamp(fibre.shift + CUTICLE - fibre.sin_v, -1.0, 1.0);
        let cos_l = sqrt(max(1.0 - sin_l * sin_l, 0.0));
        let l = -cos_l * vp + sin_l * fibre.b;
        let cos_d = max(cos(0.5 * abs(asin(fibre.sin_v) - asin(sin_l))), 0.05);
        let fr = fresnel(cos_d);
        ambient += environment(l, blur) * absorb(base, 0.5 / cos_d)
            * ((1.0 - fr) * (1.0 - fr) * fibre.backlit * horizon(n_out, l) * through_share(base));
    }
    {
        // TRT: from the viewer's side (phi = 0); its azimuthal function integrates to 0.76.
        let sin_l = clamp(fibre.shift + 4.0 * CUTICLE - fibre.sin_v, -1.0, 1.0);
        let cos_l = sqrt(max(1.0 - sin_l * sin_l, 0.0));
        let l = cos_l * vp + sin_l * fibre.b;
        let cos_d = max(cos(0.5 * abs(asin(fibre.sin_v) - asin(sin_l))), 0.05);
        let fr = fresnel(cos_d * 0.5);
        ambient += environment(l, clamp(blur + 0.15, 0.0, 1.0)) * absorb(base, 0.8 / cos_d)
            * (0.76 * (1.0 - fr) * (1.0 - fr) * fr);
    }
    {
        // Scattering: irradiance around the fibre, between the direction to the viewer and
        // the outer side of the card.
        let n_s = normalize(vp + n_view);
        let irradiance = sh_irradiance(rotate_y(n_s, -yaw)) * lighting.env_scale.rgb / PI;
        let luma = max(dot(base, vec3<f32>(0.2126, 0.7152, 0.0722)), 1e-4);
        let tint = pow(max(base / luma, vec3<f32>(1e-4)), vec3<f32>(1.0 - env_occlusion));
        ambient += scatter_color(base) * tint * irradiance * fibre.scatter;
    }
    color += ambient * env_occlusion;

    var mapped = tonemap_soft_clip(color * lighting.params.y);
    if hair.modes.y > 0.5 {
        // Unlit: only the silhouette counts.
        mapped = vec3<f32>(0.0);
    }
    let view = u32(hair.modes.z + 0.5);
    if view != 0u {
        // One channel of the maps, without light. The target is sRGB: the albedo is linear
        // already, the data channels are shown with the grey they have in the texture.
        var shown = base;
        switch view {
            case 2u { shown = vec3<f32>(1.0); }
            case 3u { shown = display_grey(vec3<f32>(data.r)); }
            case 4u { shown = display_grey(vec3<f32>(data.g)); }
            case 5u { shown = display_grey(vec3<f32>(data.b)); }
            case 6u { shown = display_grey(vec3<f32>(clamp(flow, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)); }
            case 7u { shown = display_grey(vec3<f32>(data.a)); }
            default {}
        }
        mapped = shown;
    }

    // Coverage -> number of samples, dithered between the two nearest counts. The same
    // pixel of another card (another triangle seed) gets another threshold and another
    // rotation of the sample order, so cards behind each other do not hide in step.
    //
    // Progressive anti-aliasing: the vertex shader moves the seed on with every sample of a
    // still picture, which moves the threshold on by the golden ratio (the mean number of
    // samples of a pixel reaches its coverage as fast as a sequence can) and turns the sample
    // order differently each time.
    let noise = fract(gradient_noise(floor(in.clip.xy)) + in.seed);
    let count = u32(clamp(floor(coverage * SAMPLES + noise), 0.0, SAMPLES));
    let bits = (1u << count) - 1u;
    let turn = u32(fract(noise * 7.31 + in.seed * 3.17) * SAMPLES) % 4u;
    let mask = ((bits << turn) | (bits >> (4u - turn))) & 15u;

    var out: FsOut;
    out.color = vec4<f32>(mapped, 1.0);
    out.mask = mask;
    return out;
}
