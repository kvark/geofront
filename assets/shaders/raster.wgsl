#include "brdf.inc.wgsl"
#include "color.inc.wgsl"
#include "skin.inc.wgsl"

#use MAX_LOCAL_LIGHTS

struct LocalLight {
    position_range: vec4<f32>,
    intensity: vec4<f32>,
    direction: vec4<f32>,
    // x: inner cosine, y: outer cosine, z: falloff exponent, w: spot flag
    spot: vec4<f32>,
}

struct LocalLightParams {
    // x: submitted light count, y: stochastic seed
    count_seed: vec4<f32>,
    lights: array<LocalLight, MAX_LOCAL_LIGHTS>,
}

struct RasterFrameParams {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    // direction towards the light
    light_dir: vec4<f32>,
    light_color: vec4<f32>,
    // w component is a flag for the procedural space sky
    ambient_color: vec4<f32>,
    // x: environment map enabled, y: the surface needs sRGB encoding
    settings: vec4<f32>,
    // x: enabled, y: strength, z: receiver normal bias, w: light-dir bias
    shadow_params: vec4<f32>,
}

struct RasterDrawParams {
    model: mat4x4<f32>,
    // Rotation of the object/geometry transform. Skinning assumes uniform
    // scale, so a quaternion is sufficient for normals.
    normal_quat: vec4<f32>,
    base_color_factor: vec4<f32>,
    emissive_factor: vec4<f32>,
    // x: normal scale, y: metalness, z: roughness
    material: vec4<f32>,
}

struct ShadowFrameParams {
    light_view_proj: mat4x4<f32>,
}

struct ShadowDrawParams {
    model: mat4x4<f32>,
}

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec3<f32>,
    @location(3) bitangent: vec3<f32>,
    @location(4) uv: vec2<f32>,
    // G1 cel: 0 rigid, 1 skinned (mech / Angel), 2 inverted-hull outline.
    @location(5) @interpolate(flat) kind: f32,
    // Part-local coordinates so CLASS_UNIT panel seams & organic grain stay
    // locked to each rigid limb as it swings and rotates.
    @location(6) local_pos: vec3<f32>,
}

var<uniform> frame_params: RasterFrameParams;
var<uniform> light_params: LocalLightParams;
var<uniform> draw_params: RasterDrawParams;
var samp: sampler;
var base_color_tex: texture_2d<f32>;
var normal_tex: texture_2d<f32>;
// green channel is roughness, blue channel is metalness
var metallic_roughness_tex: texture_2d<f32>;
var emissive_tex: texture_2d<f32>;
var shadow_samp: sampler_comparison;
var shadow_tex: texture_depth_2d;

var<uniform> shadow_frame_params: ShadowFrameParams;
var<uniform> shadow_draw_params: ShadowDrawParams;

// Geofront spawns each outlined visual twice; the copy has a negative scale,
// i.e. a mirrored (det < 0) model matrix. That is the inverted-hull flag.
fn is_outline_hull(model: mat4x4<f32>) -> bool {
    return determinant(mat3x3<f32>(model[0].xyz, model[1].xyz, model[2].xyz)) < 0.0;
}

// Geofront tags Angels with color_tint alpha 0.5 (alpha is otherwise unused:
// the raster pass is opaque). Angels get a light AT-glow line instead of ink
// so a violet silhouette still separates from a dark canyon wall.
fn is_angel() -> bool {
    let a = draw_params.base_color_factor.a;
    return a > 0.3 && a < 0.7;
}

// Procedural skyline geometry (src/procgen): the UV channel carries the
// surface class (50 + class) and a per-building seed. Outline hulls on those
// models are baked geometry: Blade's procedural models cannot be mirrored, so
// the hull geometry is flagged by metalness > 4 per draw, and by
// bitangent_sign = 2 per vertex for the shadow pass.
const CLASS_CONCRETE: i32 = 1;
const CLASS_GLASS: i32 = 2;
// Procedural units (src/procgen/units.rs): lit and rimmed like skinned mechs.
const CLASS_UNIT: i32 = 5;

fn proc_class(uv: vec2<f32>) -> i32 {
    return select(0, i32(floor(uv.x - 49.5)), uv.x > 49.5);
}

fn is_hull_draw() -> bool {
    return is_outline_hull(draw_params.model) || draw_params.material.y > 4.0;
}

// Self-lit draws (beacons, lamps, city lights, ridge haze): strong emissive
// on a fully rough material. Uniform per draw, so branching on it is safe.
fn is_flat_emissive_draw() -> bool {
    return dot(draw_params.emissive_factor.rgb, vec3<f32>(1.0)) > 2.5 && draw_params.material.z > 0.95;
}

// Outline hulls cast no shadow: park them outside the clip volume.
const CULLED_POS: vec4<f32> = vec4<f32>(2.0, 2.0, 2.0, 1.0);

@vertex
fn raster_shadow_vs(input: Vertex) -> @builtin(position) vec4<f32> {
    if (is_outline_hull(shadow_draw_params.model) || input.bitangent_sign > 1.5) {
        return CULLED_POS;
    }
    let world = shadow_draw_params.model * vec4<f32>(input.position, 1.0);
    return shadow_frame_params.light_view_proj * world;
}

@vertex
fn raster_shadow_skinned_vs(input: Vertex, skin_input: SkinVertex) -> @builtin(position) vec4<f32> {
    if (is_outline_hull(shadow_draw_params.model)) {
        return CULLED_POS;
    }
    let skinned = apply_affine(skin_blend(skin_input), input.position);
    let world = shadow_draw_params.model * vec4<f32>(skinned, 1.0);
    return shadow_frame_params.light_view_proj * world;
}

// GLES requires a fragment stage even for a depth-only render pass.
@fragment
fn raster_shadow_fs() {}

fn quat_rotate(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

fn raster_vertex(
    input: Vertex,
    position: vec3<f32>,
    normal: vec3<f32>,
    tangent: vec3<f32>,
    bitangent_sign: f32,
    skinned: bool,
) -> VertexOutput {
    var out: VertexOutput;
    var pos_world = draw_params.model * vec4<f32>(position, 1.0);
    let unit_proc = proc_class(input.tex_coords) == CLASS_UNIT;
    out.kind = select(0.0, 1.0, skinned || unit_proc);
    if (is_hull_draw()) {
        // Un-mirror (M * -p == the base visual), then extrude along the
        // world normal by a near-constant screen width: ~0.0042 rad is
        // about 3 px at 720p. Clamp so close-ups stay inked, not slabbed.
        // Pushing the hull away from the camera hides it inside ledges and
        // window insets, so ink lands on silhouettes and big depth steps.
        // Baked hulls (procedural models) are not mirrored: sign +1.
        let sgn = select(1.0, -1.0, is_outline_hull(draw_params.model));
        let n_world = normalize((draw_params.model * vec4<f32>(sgn * normal, 0.0)).xyz);
        let base = draw_params.model * vec4<f32>(sgn * position, 1.0);
        let w = (frame_params.view_proj * base).w;
        let width = clamp(w * 0.0042, 0.02, 0.14) * select(1.0, 1.35, is_angel());
        let away = normalize(base.xyz - frame_params.camera_pos.xyz);
        // Units are thin and close: a push would sink their ink into the body.
        let push = select(0.05 + w * 0.004, 0.0, skinned || unit_proc);
        pos_world = vec4<f32>(base.xyz + n_world * width + away * push, 1.0);
        out.kind = 2.0;
    }
    out.clip_pos = frame_params.view_proj * pos_world;
    out.world_pos = pos_world.xyz;
    // GLES 3.00 requires matching uniform blocks in vs+fs. The multiply is
    // zero, so lighting does not leak into the vertex stage.
    out.world_pos.x += light_params.count_seed.x * 0.0;
    let n = normalize(quat_rotate(draw_params.normal_quat, normal));
    let t = normalize(quat_rotate(draw_params.normal_quat, tangent));
    let b = normalize(cross(n, t)) * bitangent_sign;
    out.normal = n;
    out.tangent = t;
    out.bitangent = b;
    out.uv = input.tex_coords;
    out.local_pos = position;
    return out;
}

@vertex
fn raster_vs(input: Vertex) -> VertexOutput {
    return raster_vertex(
        input,
        input.position,
        decode_normal(input.normal),
        decode_normal(input.tangent),
        input.bitangent_sign,
        false,
    );
}

@vertex
fn raster_skinned_vs(input: Vertex, skin_input: SkinVertex) -> VertexOutput {
    let skin = skin_blend(skin_input);
    let linear = skin_linear(skin);
    return raster_vertex(
        input,
        apply_affine(skin, input.position),
        linear * decode_normal(input.normal),
        linear * decode_normal(input.tangent),
        input.bitangent_sign * sign(determinant(linear)),
        true,
    );
}

fn map_equirect_dir_to_uv(dir: vec3<f32>) -> vec2<f32> {
    let yaw = atan2(dir.x, dir.z);
    let pitch = asin(clamp(dir.y, -1.0, 1.0));
    return vec2<f32>((yaw / PI + 1.0) * 0.5, pitch / PI + 0.5);
}

fn directional_shadow(world_pos: vec3<f32>, n: vec3<f32>) -> f32 {
    if (frame_params.shadow_params.x < 0.5) {
        return 1.0;
    }
    let light_dir = normalize(frame_params.light_dir.xyz);
    let ndotl = max(dot(n, light_dir), 0.0);
    // Mild slope scale: dense skinned panels need extra bias at grazing angles,
    // but a hard floor near 0.35 lifts ground receivers out of contact shadows
    // under a low dusk key.
    let normal_bias = frame_params.shadow_params.z * (1.0 + 0.75 * (1.0 - ndotl));
    let depth_bias = frame_params.shadow_params.w;
    let receiver = world_pos + n * normal_bias + light_dir * depth_bias;
    let clip = frame_params.light_view_proj * vec4<f32>(receiver, 1.0);
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (ndc.z <= 0.0 || ndc.z >= 1.0 || any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) {
        return 1.0;
    }

    // Four bilinear comparison samples give a compact 4x4 percentage-closer filter.
    let texel = 1.0 / f32(textureDimensions(shadow_tex).x);
    let reference = ndc.z;
    var visibility = 0.0;
    visibility += textureSampleCompare(shadow_tex, shadow_samp, uv + vec2<f32>(-0.75, -0.75) * texel, reference);
    visibility += textureSampleCompare(shadow_tex, shadow_samp, uv + vec2<f32>( 0.75, -0.75) * texel, reference);
    visibility += textureSampleCompare(shadow_tex, shadow_samp, uv + vec2<f32>(-0.75,  0.75) * texel, reference);
    visibility += textureSampleCompare(shadow_tex, shadow_samp, uv + vec2<f32>( 0.75,  0.75) * texel, reference);
    visibility *= 0.25;
    return mix(1.0, visibility, frame_params.shadow_params.y);
}

fn hash31(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
}

// Tokyo-3 dusk sky (pre-Reinhard), shared by the sky pass and the distance
// fog so far towers melt into exactly the colour behind them. Low sun at
// the key-light azimuth: gold glow and a hot core around it, rose haze on
// the far side, magenta-violet shelf, indigo zenith, flat anime stratus.
fn dusk_sky(dir: vec3<f32>, cam_low: f32, sun_in: vec3<f32>, clouds: bool) -> vec3<f32> {
    let sun = normalize(sun_in);
    let e = max(dir.y, -0.02);
    let sd = max(dot(dir, sun), 0.0);
    let glow = pow(sd, 4.0);
    let core = pow(sd, 40.0);
    let low = mix(vec3<f32>(2.05, 0.62, 0.24), vec3<f32>(3.6, 1.25, 0.2), glow);
    let shelf = mix(vec3<f32>(0.95, 0.24, 0.32), vec3<f32>(2.3, 0.6, 0.26), glow);
    let indigo = vec3<f32>(0.05, 0.04, 0.16);
    var c = mix(low, shelf, smoothstep(0.0, 0.2, e));
    c = mix(c, indigo, smoothstep(0.16, 0.8, e));
    if (clouds) {
        // Flat two-tone stratus streaks, stretched toward the horizon.
        let p = dir.xz / (e + 0.16);
        let w = sin(p.x * 1.3 + sin(p.y * 0.9) * 1.7) * sin(p.y * 2.3 + p.x * 0.45)
            + 0.5 * sin(p.x * 3.1 - p.y * 1.1);
        let body = smoothstep(0.28, 0.4, w) * smoothstep(0.02, 0.1, e) * (1.0 - smoothstep(0.35, 0.65, e));
        let rim = smoothstep(0.28, 0.4, w) - smoothstep(0.48, 0.6, w);
        let lit = mix(vec3<f32>(1.4, 0.34, 0.26), vec3<f32>(3.2, 1.05, 0.26), glow);
        let under = vec3<f32>(0.36, 0.09, 0.16);
        let cloud_col = mix(under, lit, clamp(0.35 + rim * 0.9 + glow * 0.6, 0.0, 1.0));
        c = mix(c, cloud_col, body * 0.78);
    }
    // Sun disc + bloom core.
    c += vec3<f32>(5.0, 2.2, 0.7) * smoothstep(0.9988, 0.9996, sd);
    c += vec3<f32>(3.6, 1.15, 0.25) * core * 0.45;
    // The street camera looks along the canyon: keep the band dimmer there.
    return c * mix(1.0, 0.5, cam_low);
}

fn angular_attenuation(light: LocalLight, direction_to_light: vec3<f32>) -> f32 {
    if (light.spot.w < 0.5) {
        return 1.0;
    }
    let cosine = dot(light.direction.xyz, -direction_to_light);
    let width = light.spot.x - light.spot.y;
    if (width <= 0.00001) {
        return select(0.0, 1.0, cosine >= light.spot.y);
    }
    let blend = clamp((cosine - light.spot.y) / width, 0.0, 1.0);
    return pow(blend, light.spot.z);
}

struct LocalShade {
    // Demodulated diffuse irradiance (times albedo later), and specular.
    diffuse: vec3<f32>,
    specular: vec3<f32>,
}

fn shade_local_light(mat: Material, n: vec3<f32>, v: vec3<f32>, world_pos: vec3<f32>) -> LocalShade {
    var out = LocalShade(vec3<f32>(0.0), vec3<f32>(0.0));
    let count = min(u32(light_params.count_seed.x), MAX_LOCAL_LIGHTS);
    if (count == 0u) {
        return out;
    }

    // Deterministic sum of every submitted local light. Blade's stock path uses
    // a 1-light spatial reservoir (hash31 on world_pos) that shows up as
    // dithered grain on lavapipe façades, asphalt, and mech plates. Geofront
    // stays under MAX_LOCAL_LIGHTS=8, so a full loop is cheap and stable.
    for (var i = 0u; i < MAX_LOCAL_LIGHTS; i++) {
        if (i >= count) {
            break;
        }
        let light = light_params.lights[i];
        let delta = light.position_range.xyz - world_pos;
        let dist2 = max(dot(delta, delta), 0.04);
        let dist = sqrt(dist2);
        let range = max(light.position_range.w, 0.01);
        let falloff = max(1.0 - dist / range, 0.0);
        if (falloff <= 0.0) {
            continue;
        }
        let ldir = delta / dist;
        let brdf = evaluate_brdf(mat, n, v, ldir);
        let atten = angular_attenuation(light, ldir) * falloff * falloff / dist2;
        let radiance = light.intensity.xyz * atten;
        out.diffuse += brdf.diffuse * radiance;
        out.specular += brdf.specular * radiance;
    }
    return out;
}

// Anti-aliased hard step: one-pixel-wide band edge, no smooth falloff.
fn cel_step(edge: f32, x: f32) -> f32 {
    let w = max(fwidth(x), 1e-4);
    return clamp((x - edge) / w + 0.5, 0.0, 1.0);
}

// G1 key ramp, 3 flat bands: shadow (ambient only), half-tone, lit.
fn cel_key(x: f32) -> f32 {
    return 0.5 * cel_step(0.06, x) + 0.5 * cel_step(0.42, x);
}

// Posterize local-light irradiance by luminance, keeping its hue: the
// sodium pools become flat discs with a hot core instead of soft blobs.
fn cel_local(e: vec3<f32>) -> vec3<f32> {
    let l = compute_luminocity(e);
    let hue = e / max(l, 1e-4);
    let level = 0.2 * cel_step(0.14, l) + 0.35 * cel_step(0.3, l) + 0.9 * cel_step(1.1, l);
    return hue * level;
}

@fragment
fn raster_fs(input: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    // Inverted-hull ink, first and cheap (no textures, lights or shadow
    // taps): only the hull's back faces survive, so ink shows just outside
    // silhouettes and at depth steps between parts. Far ink sinks into the
    // dusk haze so the skyline does not go black-on-black. The branch is on
    // a uniform, so the derivatives below stay in uniform control flow.
    if (is_hull_draw()) {
        if (front_facing) {
            discard;
        }
        let ink_dist = length(frame_params.camera_pos.xyz - input.world_pos);
        let ink_fog = 1.0 - exp(-max(ink_dist - 14.0, 0.0) * 0.018);
        let ink = mix(vec3<f32>(0.018, 0.012, 0.03), vec3<f32>(0.33, 0.13, 0.06), clamp(ink_fog * 2.0, 0.0, 0.6));
        // Angels: pale lilac-orange glow line (pre-Reinhard), not ink.
        let glow = vec3<f32>(2.6, 1.5, 2.2);
        // Player Evas in a kill shot: tint alpha 0.85, a warm rim line so
        // they read against the dusk even at the wide shot's distance.
        let rim = vec3<f32>(3.2, 2.4, 1.4);
        let ta = draw_params.base_color_factor.a;
        var line = select(ink, glow, is_angel());
        line = select(line, rim, ta > 0.8 && ta < 0.9);
        let ink_mapped = line / (line + vec3<f32>(1.0));
        return vec4<f32>(encode_surface_color(ink_mapped, frame_params.settings.y > 0.5), 1.0);
    }
    if (is_flat_emissive_draw()) {
        // Beacons, hazard lamps, city lights, ridge haze: flat self-lit colour.
        var lamp = draw_params.emissive_factor.rgb;
        let tag_a = draw_params.base_color_factor.a;
        // Saturated lamps (the Angel cross): tint alpha 0.25 (opaque) or
        // 4 + opacity (screen-door). The colour is scaled by its brightest
        // channel instead of Reinhard, so a hot orange stays orange, not cream.
        let saturated = (tag_a > 0.225 && tag_a < 0.3) || tag_a > 3.5;
        // FX draws (tint alpha 0.2, render/fx.rs) fade and flicker via tint.
        if (tag_a < 0.3) {
            lamp *= draw_params.base_color_factor.rgb;
        }
        // Screen-door translucent lamps (overview traffic streaks): tint
        // alpha 2 + opacity, the same Bayer pattern as the smoke.
        if (tag_a > 1.5) {
            lamp *= draw_params.base_color_factor.rgb;
            var bayer_l = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
            let lx = u32(input.clip_pos.x) & 3u;
            let ly = u32(input.clip_pos.y) & 3u;
            if (clamp(tag_a - select(2.0, 4.0, saturated), 0.0, 1.0) <= (bayer_l[ly * 4u + lx] + 0.5) / 16.0) {
                discard;
            }
        }
        var mapped = lamp / (lamp + vec3<f32>(1.0));
        if (saturated) {
            mapped = lamp / max(max(lamp.r, max(lamp.g, lamp.b)), 1.0);
        }
        return vec4<f32>(encode_surface_color(mapped, frame_params.settings.y > 0.5), 1.0);
    }
    let mr_sample = textureSample(metallic_roughness_tex, samp, input.uv);
    var base_color = textureSample(base_color_tex, samp, input.uv).rgb * draw_params.base_color_factor.rgb;

    var n = normalize(input.normal);
    let normal_scale = draw_params.material.x;
    if (normal_scale > 0.0) {
        let raw_unorm = textureSample(normal_tex, samp, input.uv).xy;
        let n_xy = normal_scale * (2.0 * raw_unorm - 1.0);
        let n_z = sqrt(max(0.0, 1.0 - dot(n_xy, n_xy)));
        let n_tangent = normalize(vec3<f32>(n_xy, n_z));
        let tbn = mat3x3<f32>(normalize(input.tangent), normalize(input.bitangent), n);
        n = normalize(tbn * n_tangent);
    }

    // Kenney city UVs sit on solid colormap swatches, so stretched façades read
    // as mosaic blocks. Soft world-space panel seams + local contrast sell
    // painted concrete/metal without a higher-res art pass, and without
    // per-pixel hash grain.
    let pclass = proc_class(input.uv);
    // Kenney-era painted seams/windows apply to legacy geometry only.
    let legacy = select(0.0, 1.0, pclass == 0);
    let wall_amt = smoothstep(0.45, 0.88, 1.0 - abs(n.y));
    let along = select(input.world_pos.x, input.world_pos.z, abs(n.x) > abs(n.z));
    let seam_y = abs(fract(input.world_pos.y * 1.05) - 0.5);
    let seam_x = abs(fract(along * 0.62) - 0.5);
    let seams = legacy * wall_amt * (
        smoothstep(0.47, 0.50, seam_y) * 0.16
        + smoothstep(0.47, 0.50, seam_x) * 0.08
    );
    let paint = 0.035 * sin(input.world_pos.x * 0.55 + input.world_pos.z * 0.31)
        * sin(input.world_pos.y * 0.42 + input.world_pos.x * 0.18);
    let luma = dot(base_color, vec3<f32>(0.30, 0.52, 0.18));
    let contrasted = mix(vec3<f32>(luma), base_color, 1.22);
    base_color = mix(base_color, contrasted, 0.55) * (1.0 - seams + paint * legacy);

    // Tokyo-3 façades for the procedural skyline: ribbon-window bands on
    // armoured concrete, mullioned curtain glass mirroring the dusk sky,
    // sparse lit panes per building. Fades out at distance (no moire).
    let w_con = select(0.0, 1.0, pclass == CLASS_CONCRETE);
    let w_gls = select(0.0, 1.0, pclass == CLASS_GLASS);
    let pdetail = 1.0 - smoothstep(60.0, 170.0, length(frame_params.camera_pos.xyz - input.world_pos));
    let bseed = input.uv.y;
    let yy = input.world_pos.y;
    let floor_h = 1.2;
    let fy = fract(yy / floor_h);
    let ribbon = smoothstep(0.14, 0.19, fy) * (1.0 - smoothstep(0.6, 0.65, fy));
    let col_w = mix(0.42, 0.7, fract(bseed * 7.0));
    let cu = along / col_w;
    let mull = smoothstep(0.42, 0.5, abs(fract(cu) - 0.5));
    let lit_h = hash31(vec3<f32>(floor(cu), floor(yy / floor_h), floor(bseed * 97.0)));
    let lit_on = step(0.9 - 0.2 * fract(bseed * 13.0), lit_h);
    let warm_or_cyan = mix(vec3<f32>(1.7, 0.95, 0.32), vec3<f32>(0.4, 1.0, 1.25), step(0.8, fract(bseed * 31.0 + lit_h * 7.0)));
    let sky_refl = mix(vec3<f32>(0.34, 0.16, 0.2), vec3<f32>(0.1, 0.13, 0.4), smoothstep(2.0, 24.0, yy));
    var proc_emit = vec3<f32>(0.0);
    let band = w_con * ribbon * wall_amt * smoothstep(0.9, 1.5, yy) * pdetail;
    let rib = band * (1.0 - mull);
    base_color = mix(base_color, vec3<f32>(0.03, 0.085, 0.13), rib * 0.92);
    proc_emit += rib * lit_on * warm_or_cyan * (0.35 + 0.45 * lit_h);
    proc_emit += rib * (1.0 - lit_on) * sky_refl * 0.3;
    let g_floor = smoothstep(0.455, 0.5, abs(fy - 0.5));
    let g_mull = smoothstep(0.46, 0.5, abs(fract(along / 1.1) - 0.5));
    let g_lines = 1.0 - 0.55 * w_gls * wall_amt * pdetail * max(g_floor, g_mull);
    base_color *= g_lines;
    let g_pane = w_gls * wall_amt * pdetail * ribbon * (1.0 - g_mull);
    proc_emit += w_gls * wall_amt * g_lines * sky_refl * 0.5;
    proc_emit += g_pane * lit_on * warm_or_cyan * 0.5;

    // Procedural painted surface detail for 3D Evas and Angels (CLASS_UNIT).
    // input.uv.y encodes the material grain class:
    //   0.1 = Eva armor plate (crisp mecha panel seams + subtle bevel sheen)
    //   0.3 = Eva ribbed under-suit / neck / waist / umbilical cable
    //   0.5 = Angel organic hide / glossy chitin (sinew contour grain)
    //   0.7 = Angel ivory bone (micro-striations & crevice darkening)
    //   0.9 = Emissive core / eyes / whips (clean, un-patterned)
    let w_unit = select(0.0, 1.0, pclass == CLASS_UNIT);
    var unit_rough = clamp(draw_params.material.z * mr_sample.y, 0.0, 1.0);
    if w_unit > 0.5 && pdetail > 0.01 {
        let u_mat = input.uv.y;
        let lp = input.local_pos;
        if u_mat < 0.2 {
            // Eva armor: crisp anime mecha panel seams & subtle metallic sheen,
            // locked to part-local coordinates so seams never slide on swinging limbs.
            let py = abs(fract(lp.y * 3.0) - 0.5);
            let px = abs(fract((lp.x + lp.z) * 2.4) - 0.5);
            let seam = max(smoothstep(0.472, 0.498, py), smoothstep(0.480, 0.498, px) * 0.78);
            let bevel = smoothstep(0.445, 0.472, py) * (1.0 - smoothstep(0.472, 0.49, py)) * 0.10;
            base_color *= (1.0 - seam * 0.26 * pdetail + bevel * pdetail);
            unit_rough = clamp(unit_rough - bevel * 0.25, 0.15, 0.95);
        } else if u_mat < 0.4 {
            // Eva ribbed elastomer under-suit & umbilical cable (part-local).
            let rib = 0.5 + 0.5 * sin(lp.y * 42.0 + (lp.x + lp.z) * 16.0);
            base_color *= mix(0.84, 1.06, rib * pdetail);
        } else if u_mat < 0.6 {
            // Angel organic hide / glossy chitin: sinew striations (part-local).
            let sinew = sin(lp.y * 16.0 + sin(lp.x * 7.0 - lp.z * 7.0) * 1.6);
            let grain = smoothstep(-0.2, 0.85, sinew);
            base_color *= mix(0.88, 1.08, grain * pdetail);
            unit_rough = clamp(unit_rough + (0.5 - grain) * 0.10, 0.18, 0.92);
        } else if u_mat < 0.8 {
            // Angel ivory bone: warm striation & subtle fissure darkening (part-local).
            let crack = abs(fract(lp.y * 5.8 + sin(lp.x * 10.0 + lp.z * 10.0) * 0.18) - 0.5);
            let fissure = smoothstep(0.46, 0.498, crack);
            base_color *= (1.0 - fissure * 0.18 * pdetail);
        }
    }

    let mat = material_from_metallic_roughness(
        base_color,
        clamp(draw_params.material.y * mr_sample.z, 0.0, 1.0),
        unit_rough,
    );

    let v = normalize(frame_params.camera_pos.xyz - input.world_pos);
    let l = normalize(frame_params.light_dir.xyz);

    // G1 cel key: flat shadow (hard PCF threshold) x Lambert, quantized to
    // three bands. Peak matches the old Lambert lobe at ~60° so overall
    // exposure stays where #29/#30 graded it.
    let brdf = evaluate_brdf(mat, n, v, l);
    let shadow_hard = cel_step(0.5, directional_shadow(input.world_pos, n));
    let ndotl = max(dot(n, l), 0.0);
    let key = cel_key(ndotl * shadow_hard) * 0.62 / PI;
    // Toon specular: one flat highlight shape, no GGX tail.
    let spec_l = compute_luminocity(brdf.specular);
    let spec = brdf.specular / max(spec_l, 1e-4) * cel_step(0.35, spec_l * shadow_hard) * 0.35;
    let light = (mat.diffuse_albedo * key + spec) * frame_params.light_color.xyz;
    // Shadow band leans cool violet (anime dusk), not neutral gray.
    let ambient = evaluate_ambient(mat) * frame_params.ambient_color.xyz * vec3<f32>(1.0, 0.92, 1.0);
    // Quaternius mechs ship base_color_factor=1.45 and a flat 0.14 gray
    // emissive. Blade multiplies color_tint into base_color only, so that
    // gray emissive was a white floor under pale plates and a gray haze
    // on shadowed Angels — team colors died in the Reinhard midtones.
    var emissive = draw_params.emissive_factor.rgb * textureSample(emissive_tex, samp, input.uv).rgb;
    emissive *= draw_params.base_color_factor.rgb;
    let local_raw = shade_local_light(mat, n, v, input.world_pos);
    let local_spec_l = compute_luminocity(local_raw.specular);
    let local = mat.diffuse_albedo * cel_local(local_raw.diffuse)
        + local_raw.specular * cel_step(0.25, local_spec_l);

    // Cool anime rim / fresnel. A strong street-level rim was filling the
    // canyon like noon; keep a hard plate edge, not a cyan wash.
    let ndotv = max(dot(n, v), 0.0);
    // Cel rim: a flat band on mechs/Angels only (kind 1); boxy façades would
    // light whole grazing walls with a hard step.
    let is_unit = step(0.5, input.kind) * (1.0 - step(1.5, input.kind));
    // Façade rim off on raised ledge tops/soffits: seen edge-on from the
    // street it drew pale streaks along every floor line. The street and the
    // surface overview's rooftops keep it.
    let ledge = smoothstep(0.3, 0.7, abs(n.y)) * smoothstep(0.3, 0.8, input.world_pos.y)
        * smoothstep(14.0, 5.0, frame_params.camera_pos.y);
    let wall_rim = 0.5 * pow(1.0 - ndotv, 2.6) * (1.0 - ledge);
    // Angels get a wider flat band so their body edge also lifts off dark walls.
    let unit_rim = select(0.2 * cel_step(0.8, 1.0 - ndotv), 0.45 * cel_step(0.62, 1.0 - ndotv), is_angel());
    let rim = mix(wall_rim, unit_rim, is_unit);
    let street = smoothstep(5.0, 1.6, input.world_pos.y);
    // 1 in the battle street camera (~3m), ~0 from the surface overview (~18m).
    let cam_low = smoothstep(14.0, 5.0, frame_params.camera_pos.y);
    let rim_col = vec3<f32>(0.55, 0.85, 1.45) * rim * mix(0.70, 0.32, cam_low) * (0.85 + 0.35 * street);

    // Lit office windows on tall vertical façades only (y > ~3 m) so mech
    // plates are not stamped. Smaller, less regular panes: higher frequency,
    // per-floor stagger, per-pane size/occupancy — no per-pixel noise.
    let facade = legacy * wall_amt * smoothstep(2.6, 3.5, input.world_pos.y);
    let freq_x = 1.85;
    let freq_y = 1.55;
    let floor_id = floor(input.world_pos.y * freq_y);
    let stagger = (hash31(vec3<f32>(floor_id, 3.0, 7.0)) - 0.5) * 0.45;
    let col_id = floor(along * freq_x + stagger);
    let h = hash31(vec3<f32>(col_id, floor_id, 11.0));
    let h2 = hash31(vec3<f32>(col_id, floor_id, 29.0));
    let half_u = mix(0.08, 0.17, h2);
    let half_v = mix(0.09, 0.18, h);
    let pane_u = abs(fract(along * freq_x + stagger) - 0.5);
    let pane_v = abs(fract(input.world_pos.y * freq_y) - 0.5);
    let pane = smoothstep(half_u + 0.03, half_u - 0.01, pane_u)
        * smoothstep(half_v + 0.03, half_v - 0.01, pane_v);
    let lit = step(0.55, h) * facade * pane;
    var window_col = mix(vec3<f32>(1.55, 0.82, 0.28), vec3<f32>(0.35, 0.95, 1.15), step(0.72, h2));
    window_col *= lit * (0.55 + 0.55 * h2);
    // Subtle life: a slow shimmer on every lit pane, and now and then an
    // office (one pane in ten) switches off for a few seconds. The clock is
    // carried by a dummy light in the last slot when one is spare (see
    // Arena::sync_lights); without it the windows just hold still.
    let n_lights = min(u32(light_params.count_seed.x), MAX_LOCAL_LIGHTS);
    let clk_light = light_params.lights[max(n_lights, 1u) - 1u];
    let tclk = select(0.0, clk_light.intensity.x, n_lights > 0u && clk_light.position_range.w < 0.02);
    let shimmer = 0.9 + 0.1 * sin(tclk * (1.3 + h * 2.7) + h2 * 40.0);
    let office_off = step(0.9, h2) * step(0.8, fract(tclk * 0.09 + h * 17.0));
    window_col *= shimmer * (1.0 - 0.75 * office_off);

    // Procedural towers: hemispheric sky fill so the shadow side reads cool
    // blue-grey concrete (as in the Rebuild frames), not a black cut-out.
    let hemi = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);
    let sky_fill = mat.diffuse_albedo * mix(vec3<f32>(0.09, 0.06, 0.06), vec3<f32>(0.22, 0.24, 0.32), hemi) * select(0.0, 1.0, pclass > 0);
    var color = ambient + light + local + emissive + rim_col + window_col + proc_emit + sky_fill;

    // Light depth haze toward warm dusk. Lower density than the previous 0.38
    // wash so midtones stay a place, not a sodium fog.
    let dist = length(frame_params.camera_pos.xyz - input.world_pos);
    let fog_t = 1.0 - exp(-max(dist - 14.0, 0.0) * 0.018);
    // Near fog stays the warm street haze; far geometry melts into the
    // sky colour behind it (same dusk_sky as the sky pass, at the horizon).
    let to_p = input.world_pos - frame_params.camera_pos.xyz;
    let sky_fog = dusk_sky(normalize(vec3<f32>(to_p.x, 0.03, to_p.z)), cam_low, frame_params.light_dir.xyz, false);
    let far_fog = smoothstep(60.0, 300.0, dist);
    let mid_fog = smoothstep(18.0, 110.0, dist);
    let fog_col = mix(mix(vec3<f32>(0.95, 0.38, 0.18), sky_fog * vec3<f32>(0.62, 0.5, 0.44), mid_fog), sky_fog, far_fog);
    let fog_amt = mix(clamp(fog_t, 0.0, 0.22) * mix(1.0, 0.65, mid_fog), 0.94, far_fog);
    // Geofront cavern (space-sky flag): warm dust haze instead of dusk fog.
    let cavern = frame_params.ambient_color.w > 0.5;
    if (cavern) {
        // Rock wall ring (radius 92 around z=10): sedimentary strata with a
        // wobble, fine banding and grit so it is not a flat brown sheet.
        let wp = input.world_pos;
        let rr = length(wp.xz - vec2<f32>(0.0, 10.0));
        if (rr > 86.0) {
            let ang = atan2(wp.z - 10.0, wp.x);
            let wob = sin(ang * 7.0) * 2.2 + sin(ang * 23.0 + 1.3) * 0.7;
            let yb = wp.y + wob;
            let band = 0.5 + 0.5 * sin(yb * 0.55) * sin(yb * 0.17 + 0.8);
            let fine = fract(sin(floor(yb * 1.6) * 91.7) * 4375.85);
            let grit = fract(sin(dot(floor(vec2<f32>(ang * 900.0, wp.y * 6.0)), vec2<f32>(12.99, 78.23))) * 43758.55);
            let tone = mix(vec3<f32>(0.38, 0.3, 0.26), vec3<f32>(1.6, 1.25, 0.9), band);
            color = color * tone * (0.82 + 0.3 * fine) * (0.9 + 0.2 * grit);
        }
        color = mix(color, vec3<f32>(0.2, 0.078, 0.028), clamp(1.0 - exp(-max(dist - 20.0, 0.0) * 0.016), 0.0, 0.6));
        // Height haze: the inverted ceiling towers hang ~24–48 m up, so a
        // warm dust veil that grows with height (and a little with distance)
        // makes them read as far overhead. Floor stays clear.
        let high = smoothstep(14.0, 42.0, wp.y);
        // Hanging towers sit within ~55 m of the cavern centre; the dome
        // walls and ribs are beyond 66 m. Keep the towers' haze and thin it
        // on the outer dome and the ceiling cap so the rock stays readable.
        let dome_r = length(wp.xz - vec2<f32>(4.0, 12.0));
        let dome = max(smoothstep(58.0, 64.0, dome_r), select(0.0, 1.0, wp.y > 47.95));
        let overhead = high * mix(0.34, 0.68, smoothstep(18.0, 85.0, dist)) * mix(1.0, 0.25, dome);
        color = mix(color, vec3<f32>(0.48, 0.36, 0.24), overhead);
        // Lake: the water layer is the only cavern surface this smooth.
        // Calm teal-blue water lifts toward lighter blue at grazing angles,
        // with slow ripple bands. Extra blue offsets the warm cavern grade.
        let lake = select(0.0, 1.0, draw_params.material.z < 0.12 && n.y > 0.7 && wp.y < 1.5);
        let ndv = clamp(dot(n, v), 0.0, 1.0);
        let fres = pow(1.0 - ndv, 1.6);
        let ripple = 0.5 + 0.5 * sin(wp.x * 0.42 + wp.z * 0.19) * sin(wp.z * 0.33 - wp.x * 0.11);
        let band = smoothstep(0.35, 0.8, ripple);
        let deep = vec3<f32>(0.025, 0.30, 0.65);
        let sunlit = vec3<f32>(0.08, 0.52, 1.05);
        let water_refl = mix(deep, sunlit, clamp(fres * 0.85 + band * 0.35, 0.0, 1.0));
        color = mix(color, water_refl, lake * 0.78);
        let half_v = normalize(v + l);
        let glint = pow(max(dot(n, half_v), 0.0), 18.0);
        color += lake * (0.08 + 0.55 * glint) * band * vec3<f32>(0.08, 0.48, 0.72);
    } else {
        color = mix(color, fog_col, fog_amt);
    }

    let mapped = color / (color + vec3<f32>(1.0));
    // Stronger midtone contrast in the street camera; surface overview keeps
    // the milder S-curve so the already-dusk establishing shot does not crush.
    let contrast = mapped * mapped * (3.0 - 2.0 * mapped);
    var graded = mix(mapped, contrast, mix(0.4, 0.5, cam_low));
    if (cavern) {
        // Dusk-amber grade and a little warm film grain.
        graded = graded * vec3<f32>(1.1, 0.94, 0.74);
        let grain = fract(sin(dot(input.clip_pos.xy, vec2<f32>(12.9898, 78.233))) * 43758.5453) - 0.5;
        graded = graded + vec3<f32>(1.0, 0.7, 0.4) * grain * 0.05 * (0.4 + graded.r);
    }
    // Screen-door alpha for smoke (render/fx.rs): tint alpha 2 + opacity.
    // Done last so the derivative-using code above stays uniform.
    if (draw_params.base_color_factor.a > 1.5) {
        var bayer = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
        let bx = u32(input.clip_pos.x) & 3u;
        let by = u32(input.clip_pos.y) & 3u;
        let opacity = clamp(draw_params.base_color_factor.a - 2.0, 0.0, 1.0);
        if (opacity <= (bayer[by * 4u + bx] + 0.5) / 16.0) {
            discard;
        }
    }
    return vec4<f32>(encode_surface_color(graded, frame_params.settings.y > 0.5), 1.0);
}

struct SkyOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
}

var<uniform> sky_params: RasterFrameParams;
var env_map: texture_2d<f32>;

@vertex
fn raster_sky_vs(@builtin(vertex_index) vertex_id: u32) -> SkyOutput {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let pos = positions[vertex_id];
    var out: SkyOutput;
    out.clip_pos = vec4<f32>(pos, 1.0, 1.0);
    out.ndc = pos;
    return out;
}

@fragment
fn raster_sky_fs(input: SkyOutput) -> @location(0) vec4<f32> {
    // Use z=0 (near plane) instead of z=1 (far plane) to avoid precision
    // issues: with far=1e9, inv_view_proj produces w≈1e-9 at z=1, causing
    // inf/NaN after perspective divide on mobile GPUs.
    let ndc = vec4<f32>(input.ndc, 0.0, 1.0);
    let world = sky_params.inv_view_proj * ndc;
    let world_pos = world.xyz / world.w;
    let dir = normalize(world_pos - sky_params.camera_pos.xyz);
    let env_enabled = sky_params.settings.x > 0.5;
    var color = vec3<f32>(0.0);
    if (env_enabled) {
        let uv = map_equirect_dir_to_uv(dir);
        color = textureSampleLevel(env_map, samp, uv, 0.0).xyz;
    } else {
        // Use ambient_color.w as a flag: values > 0.5 mean "space mode" (black sky)
        let space_mode = sky_params.ambient_color.w > 0.5;
        if (space_mode) {
            // Equal-area sky coordinates: (theta, dir.y) avoids polar bunching.
            let theta = atan2(dir.z, dir.x) + 10.0;
            let v = dir.y + 10.0;
            // Layer 1: bright stars (sparse, colored)
            {
                let uv = vec2<f32>(theta, v) * 50.0;
                let cell = floor(uv);
                let local = fract(uv) - vec2<f32>(0.5);
                var p3 = fract(vec3<f32>(cell.x, cell.y, cell.x) * vec3<f32>(0.1031, 0.1030, 0.0973));
                p3 = p3 + vec3<f32>(dot(p3, vec3<f32>(p3.y + 33.33, p3.z + 33.33, p3.x + 33.33)));
                let h = fract((p3.x + p3.y) * p3.z);
                let h2 = fract((p3.y + p3.z) * p3.x);
                let h3 = fract((p3.z + p3.x) * p3.y);
                let star_pos = vec2<f32>(h - 0.5, h2 - 0.5) * 0.8;
                let d = length(local - star_pos);
                let falloff = clamp(1.0 - d / 0.08, 0.0, 1.0);
                let b = falloff * falloff * 0.8 * step(0.92, h3);
                // Star color: cool blue, warm white, or reddish based on hash
                // Tints are saturated so they survive Reinhard tonemapping.
                let temp = h * 3.0;
                var tint = vec3<f32>(0.4, 0.55, 1.0); // blue
                if (temp > 2.0) {
                    tint = vec3<f32>(1.0, 0.4, 0.15);  // orange-red
                } else if (temp > 1.0) {
                    tint = vec3<f32>(1.0, 0.9, 0.7);   // warm yellow-white
                }
                color = color + tint * b;
            }
            // Layer 2: dim stars (dense, point-like)
            {
                let uv2 = vec2<f32>(theta, v) * 150.0;
                let cell2 = floor(uv2);
                let local2 = fract(uv2) - vec2<f32>(0.5);
                var q3 = fract(vec3<f32>(cell2.x, cell2.y, cell2.x) * vec3<f32>(0.1031, 0.1030, 0.0973));
                q3 = q3 + vec3<f32>(dot(q3, vec3<f32>(q3.y + 33.33, q3.z + 33.33, q3.x + 33.33)));
                let g = fract((q3.x + q3.y) * q3.z);
                let g2 = fract((q3.y + q3.z) * q3.x);
                let g3 = fract((q3.z + q3.x) * q3.y);
                let star_pos2 = vec2<f32>(g - 0.5, g2 - 0.5) * 0.8;
                let d2 = length(local2 - star_pos2);
                let falloff2 = clamp(1.0 - d2 / 0.06, 0.0, 1.0);
                let b2 = falloff2 * falloff2 * 0.3 * step(0.94, g3);
                // Subtle color for dim stars too
                let tint2 = mix(vec3<f32>(0.5, 0.65, 1.0), vec3<f32>(1.0, 0.7, 0.5), g);
                color = color + tint2 * b2;
            }
            // Geofront cavern: the stars become far lamps in a warm dust haze,
            // glowing amber toward the dome and dark above.
            let up = dir.y;
            var haze = mix(vec3<f32>(0.2, 0.078, 0.028), vec3<f32>(0.045, 0.018, 0.01), smoothstep(-0.2, 0.7, up));
            haze = haze + vec3<f32>(0.08, 0.03, 0.01) * smoothstep(0.5, -0.9, up);
            let grain = fract(sin(dot(input.clip_pos.xy, vec2<f32>(12.9898, 78.233))) * 43758.5453) - 0.5;
            color = haze + color * vec3<f32>(0.5, 0.3, 0.14) + vec3<f32>(1.0, 0.7, 0.4) * grain * 0.04;
        } else {
            // Tokyo-3 twilight; the same function drives the distance fog.
            let cam_low = smoothstep(14.0, 5.0, sky_params.camera_pos.y);
            color = dusk_sky(dir, cam_low, sky_params.light_dir.xyz, true);
        }
    }
    let mapped = color / (color + vec3<f32>(1.0));
    return vec4<f32>(encode_surface_color(mapped, sky_params.settings.y > 0.5), 1.0);
}
