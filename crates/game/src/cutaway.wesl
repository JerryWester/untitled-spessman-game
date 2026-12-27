// Cuts a hole in the ship between the camera and the player's head, and takes
// the roof off when the camera is above it.
// See cutaway.rs for what the values mean.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
};

struct Cutaway {
    camera: vec3<f32>,
    radius: f32,
    head: vec3<f32>,
    keep_below: f32,
    up: vec3<f32>,
    ceiling: f32,
    roof_missing: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> cutaway: Cutaway;

// How much of the surface is missing here, from 0 to 1.
fn missing(at: vec3<f32>) -> f32 {
    let height = dot(at - cutaway.head, cutaway.up);
    if height > cutaway.ceiling && cutaway.roof_missing > 0.0 {
        return cutaway.roof_missing;
    }
    let sight = cutaway.head - cutaway.camera;
    let reach = length(sight);
    if cutaway.radius <= 0.0 || reach < 0.01 {
        return 0.0;
    }
    let along = dot(at - cutaway.camera, sight / reach);
    let behind_player = along > reach - 0.45;
    let underfoot = height < cutaway.keep_below;
    if behind_player || underfoot {
        return 0.0;
    }
    let off_axis = distance(at, cutaway.camera + sight / reach * along);
    return 1.0 - smoothstep(cutaway.radius * 0.75, cutaway.radius, off_axis);
}

// A 4x4 ordered pattern, which fades the edge of the hole without sorting.
fn threshold(pixel: vec2<f32>) -> f32 {
    let p = vec2<u32>(pixel) % 4u;
    var pattern = array<f32, 16>(
        0.0, 8.0, 2.0, 10.0,
        12.0, 4.0, 14.0, 6.0,
        3.0, 11.0, 1.0, 9.0,
        15.0, 7.0, 13.0, 5.0,
    );
    return (pattern[p.y * 4u + p.x] + 0.5) / 16.0;
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    if missing(in.world_position.xyz) > threshold(in.position.xy) {
        discard;
    }

    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
