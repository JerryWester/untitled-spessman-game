//! Everything outside the ship: stars, a sun and the asteroids.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::math::DVec3;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use spessman_net::client::DrawSystems;
use spessman_net::protocol::ShipPose;
use spessman_ship::space::asteroid_field;

use crate::ship_view::shiny;

const STARS: usize = 1500;
const STAR_DISTANCE: f32 = 5000.0;

/// Something with a fixed place in the world, which is drawn relative to the ship.
#[derive(Component)]
struct Outside(DVec3);

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.004, 0.005, 0.012)))
            .insert_resource(GlobalAmbientLight {
                brightness: 220.0,
                ..default()
            })
            .add_systems(Startup, (build_sky, build_asteroids))
            .add_systems(
                PostUpdate,
                place_outside
                    .in_set(DrawSystems)
                    .before(TransformSystems::Propagate),
            );
    }
}

fn place_outside(ship: Option<Single<&ShipPose>>, mut things: Query<(&Outside, &mut Transform)>) {
    let Some(ship) = ship else { return };
    for (place, mut transform) in &mut things {
        transform.translation = (place.0 - ship.position).as_vec3();
    }
}

fn build_sky(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        DirectionalLight {
            illuminance: 9000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(3.0, 4.0, 1.5).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    let mut positions = Vec::new();
    let mut indices = Vec::new();
    for i in 0..STARS {
        // A Fibonacci spiral covers the sphere evenly. The offsets hide the pattern.
        let scatter = |salt: f32| ((i as f32 + 1.0) * salt).sin() * 43758.547 % 1.0;
        let height = 1.0 - 2.0 * (i as f32 + 0.5) / STARS as f32 + scatter(12.9898) * 0.06;
        let height = height.clamp(-1.0, 1.0);
        let around = i as f32 * 2.399_963 + scatter(78.233) * 0.8;
        let ring = (1.0 - height * height).sqrt();
        let out = Vec3::new(ring * around.cos(), height, ring * around.sin());
        let (u, v) = out.any_orthonormal_pair();
        let size = 5.0 + 7.0 * scatter(37.719).abs().powi(3);
        let first = positions.len() as u32;
        for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            positions.push(out * STAR_DISTANCE + (u * a + v * b) * size);
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }
    let stars = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_indices(Indices::U32(indices));
    commands.spawn((
        Mesh3d(meshes.add(stars)),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            cull_mode: None,
            ..default()
        })),
        NoFrustumCulling,
    ));
}

fn build_asteroids(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let cube = meshes.add(Cuboid::from_length(1.0));
    let rocks = [
        Color::srgb(0.45, 0.4, 0.36),
        Color::srgb(0.38, 0.36, 0.4),
        Color::srgb(0.52, 0.42, 0.33),
    ]
    .map(|color| materials.add(shiny(color)));

    for (i, asteroid) in asteroid_field().into_iter().enumerate() {
        let rock = rocks[i % rocks.len()].clone();
        commands
            .spawn((
                Outside(asteroid.position),
                Transform::from_translation(asteroid.position.as_vec3())
                    .with_rotation(asteroid.rotation),
                Visibility::default(),
            ))
            .with_children(|lumps| {
                for (centre, size) in asteroid.lumps {
                    lumps.spawn((
                        Mesh3d(cube.clone()),
                        MeshMaterial3d(rock.clone()),
                        Transform::from_translation(centre).with_scale(size),
                    ));
                }
            });
    }
}
