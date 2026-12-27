// SPDX-License-Identifier: GPL-3.0-or-later
//! Claimed cells. A small texture records who owns each cell (one texel
//! per cell); the shader in `claims.wesl` draws each owner's pattern from
//! it per pixel, as shapes rather than a bitmap, so the patterns are sharp
//! at every zoom level and resolution.

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use crate::palette::{self, Pattern};

pub type ClaimMaterial = ExtendedMaterial<StandardMaterial, ClaimPattern>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct ClaimPattern {
    /// One texel per cell, written by [`texel`]. Sampled with nearest
    /// filtering rather than `textureLoad` to avoid Mali's `OpImageQueryLevels`
    /// compiler crash under `wgpu-hal` 30.0.2 (`gfx-rs/wgpu#10290`).
    #[texture(100)]
    #[sampler(101)]
    pub cells: Handle<Image>,
}

impl MaterialExtension for ClaimPattern {
    fn fragment_shader() -> ShaderRef {
        "embedded://client/claims.wesl".into()
    }
}

pub struct ClaimsPlugin;

impl Plugin for ClaimsPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "claims.wesl");
        app.add_plugins(MaterialPlugin::<ClaimMaterial>::default());
    }
}

/// A cell's texel: the owner's colour, and in alpha the pattern number the
/// shader draws (0 for an unclaimed cell).
pub fn texel(owner: Option<u16>) -> [u8; 4] {
    let Some(p) = owner else { return [0; 4] };
    let [r, g, b] = palette::team_srgba(p);
    let kind = match palette::pattern(p) {
        Pattern::Diamond => 1,
        Pattern::Stripes => 2,
        Pattern::Dots => 3,
        Pattern::Cross => 4,
    };
    [r, g, b, kind]
}

/// The material for a board whose ownership texture is `cells`.
pub fn material(cells: Handle<Image>) -> ClaimMaterial {
    ExtendedMaterial {
        base: StandardMaterial {
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        },
        extension: ClaimPattern { cells },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texels_carry_the_owner_colour_and_a_pattern_number() {
        assert_eq!(texel(None), [0; 4]);
        let kinds: Vec<u8> = (0..8).map(|p| texel(Some(p))[3]).collect();
        assert_eq!(kinds, [1, 2, 3, 4, 1, 2, 3, 4]);
        let [r, g, b] = palette::team_srgba(5);
        assert_eq!(texel(Some(5))[..3], [r, g, b]);
    }
}
