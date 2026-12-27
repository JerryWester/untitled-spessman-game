//! Sees through the parts of the ship that would hide the player.
//!
//! Ships are full of small rooms, so a camera behind the player is usually on
//! the wrong side of a wall or ceiling. Every ship material uses a shader that
//! leaves a round hole along the line of sight, and that takes the whole roof off
//! once the camera is above it. Shadows ignore both, so the light in the room
//! doesn't change.

use bevy::asset::{AssetEventSystems, embedded_asset};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use spessman_net::client::DrawSystems;

/// The material of everything that is part of the ship.
pub type ShipMaterial = ExtendedMaterial<StandardMaterial, Cutaway>;

/// Where the hole is, in drawn space. The layout matches `cutaway.wesl`.
#[derive(Resource, Asset, AsBindGroup, Reflect, Clone, Copy, Debug, Default, PartialEq)]
pub struct Cutaway {
    #[uniform(100)]
    pub camera: Vec3,
    /// Radius of the hole. Zero for no hole.
    #[uniform(100)]
    pub radius: f32,
    #[uniform(100)]
    pub head: Vec3,
    /// Nothing lower than this, measured from the head, is cut.
    #[uniform(100)]
    pub keep_below: f32,
    /// Up, as the ship has it.
    #[uniform(100)]
    pub up: Vec3,
    /// Height of the ceiling, measured from the head.
    #[uniform(100)]
    pub ceiling: f32,
    /// How much of the ceiling and everything over it is missing, from 0 to 1.
    #[uniform(100)]
    pub roof_missing: f32,
}

impl MaterialExtension for Cutaway {
    fn fragment_shader() -> ShaderRef {
        "embedded://spessman/cutaway.wesl".into()
    }
}

pub struct CutawayPlugin;

impl Plugin for CutawayPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "cutaway.wesl");
        app.add_plugins(MaterialPlugin::<ShipMaterial>::default())
            .init_resource::<Cutaway>()
            .add_systems(
                PostUpdate,
                // Any later and the hole trails a frame behind a turning ship.
                share_cutaway.after(DrawSystems).before(AssetEventSystems),
            );
    }
}

fn share_cutaway(cutaway: Res<Cutaway>, mut materials: ResMut<Assets<ShipMaterial>>) {
    if cutaway.is_changed() {
        for (_, material) in materials.iter_mut() {
            material.extension = *cutaway;
        }
    }
}
