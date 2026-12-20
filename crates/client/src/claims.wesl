// SPDX-License-Identifier: GPL-3.0-or-later
//
// Claimed cells, drawn per pixel. Each player's pattern is a shape
// described by a distance function rather than a bitmap, so it stays sharp
// at any zoom and any screen resolution. Edges are smoothed over exactly
// one pixel, and once a pattern gets too small to draw cleanly it fades to
// an even tint of the same brightness instead of shimmering.
//
// `claims` holds one texel per cell: the owner's colour, and in alpha the
// pattern number (1 diamond, 2 stripes, 3 dots, 4 cross; 0 = unclaimed).
//
// Kept to plain constructs for Adreno (Snapdragon) GPUs, where claimed cells
// came out blank: cells are read by sampling texel centres with a
// nearest-neighbour sampler, not with textureLoad, whose texel fetches go
// wrong on some Adreno drivers, and patterns are picked with if-chains, not
// switch statements, which some Adreno compilers mishandle.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::main_pass_post_lighting_processing,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var claims: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var claims_sampler: sampler;

// Opacity of a claimed cell's fill, and of its pattern's marks.
const FILL: f32 = 0.1725;
const MARK: f32 = 0.47;
const SQRT_HALF: f32 = 0.70710678;

fn cell_at(c: vec2<i32>, dims: vec2<i32>) -> vec4<f32> {
    if any(c < vec2(0)) || any(c >= dims) {
        return vec4(0.0);
    }
    // The centre of texel `c`: with nearest filtering, exactly its value.
    let uv = (vec2<f32>(c) + 0.5) / vec2<f32>(dims);
    return textureSampleLevel(claims, claims_sampler, uv, 0.0);
}

fn box_sdf(q: vec2<f32>, half: vec2<f32>) -> f32 {
    let d = q - half;
    return length(max(d, vec2(0.0))) + min(max(d.x, d.y), 0.0);
}

// Signed distance to the marks of pattern `kind`, in pattern units (8 per
// cell); negative inside a mark. `u` is the position in the cell, 0..8.
// Every pattern repeats exactly at the cell edge, so neighbouring cells of
// one owner join up seamlessly.
fn mark_sdf(kind: u32, u: vec2<f32>) -> f32 {
    if kind == 1u {
        let d = abs(u.x - 4.0) + abs(u.y - 4.0);
        return (abs(d - 2.45) - 0.45) * SQRT_HALF;
    }
    if kind == 2u {
        let s = u.x + u.y - 0.5;
        let c = s - 4.0 * floor(s / 4.0);
        return (min(c, 4.0 - c) - 0.5) * SQRT_HALF;
    }
    if kind == 3u {
        let q = u - 4.0 * floor(u / 4.0) - 2.0;
        return length(q) - 0.894;
    }
    let q = abs(u - 4.0);
    return min(box_sdf(q, vec2(0.6, 2.5)), box_sdf(q, vec2(2.5, 0.6)));
}

// The share of a cell that pattern `kind`'s marks cover.
fn mark_mean(kind: u32) -> f32 {
    if kind == 1u {
        return 0.138;
    }
    if kind == 2u {
        return 0.25;
    }
    if kind == 3u {
        return 0.157;
    }
    return 0.165;
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    let dims = vec2<i32>(textureDimensions(claims));
    // Position in cells, and how many cells one pixel spans.
    let p = in.uv * vec2<f32>(dims);
    let fw = max(fwidth(p), vec2(1e-5));
    // Pixel size in pattern units: marks are drawn sharp while a pattern
    // unit spans at least about two pixels, and fade to their average
    // coverage by the time it's down to one.
    let px = max(fw.x, fw.y) * 8.0;
    let detail = 1.0 - smoothstep(0.5, 1.0, px);
    let u = fract(p) * 8.0;

    // Cell edges are filtered over one pixel: blend the four nearest cells
    // by how much of the pixel each covers.
    let q = p - 0.5;
    let base = vec2<i32>(floor(q));
    let w = clamp((q - floor(q) - 0.5) / fw + 0.5, vec2(0.0), vec2(1.0));
    var colour = vec3(0.0);
    var alpha = 0.0;
    for (var j = 0; j < 4; j++) {
        let o = vec2<i32>(j & 1, j >> 1);
        let t = cell_at(base + o, dims);
        let kind = u32(round(t.a * 255.0));
        if kind != 0u {
            let wx = select(1.0 - w.x, w.x, o.x == 1);
            let wy = select(1.0 - w.y, w.y, o.y == 1);
            let sharp = clamp(0.5 - mark_sdf(kind, u) / px, 0.0, 1.0);
            let cover = mix(mark_mean(kind), sharp, detail);
            let a = mix(FILL, MARK, cover) * wx * wy;
            colour += t.rgb * a;
            alpha += a;
        }
    }
    if alpha > 0.0 {
        colour /= alpha;
    }
    pbr_input.material.base_color = vec4(colour, alpha);

    // Unlit, then the same fog and tonemapping as every other surface.
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr_input, pbr_input.material.base_color);
    return out;
}
