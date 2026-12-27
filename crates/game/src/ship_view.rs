//! Draws the ship.
//!
//! The ship stays at the centre of the drawn world and everything outside is
//! placed around it. Crew and camera are its children. Distances from the
//! origin stay small however far the ship flies, so nothing shakes.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use spessman_net::client::DrawSystems;
use spessman_net::protocol::ShipPose;
use spessman_ship::grid::{Block, CELL, Grid};
use spessman_ship::hull::Damage;
use spessman_ship::layout::{CEILING, ShipLayout};

use crate::cutaway::{Cutaway, ShipMaterial};

/// The root of everything drawn in the ship's space.
#[derive(Component)]
pub struct ShipView;

/// The drawn part of one kind of block.
#[derive(Component)]
struct Blocks(Block);

pub struct ShipViewPlugin;

impl Plugin for ShipViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, build_ship)
            .add_systems(Update, show_damage)
            .add_systems(
                PostUpdate,
                turn_ship
                    .in_set(DrawSystems)
                    .before(TransformSystems::Propagate),
            );
    }
}

fn turn_ship(ship: Option<Single<&ShipPose>>, mut view: Single<&mut Transform, With<ShipView>>) {
    if let Some(ship) = ship {
        view.rotation = ship.rotation;
    }
}

fn build_ship(
    mut commands: Commands,
    layout: Res<ShipLayout>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ShipMaterial>>,
) {
    let mut paint = |base| {
        MeshMaterial3d(materials.add(ShipMaterial {
            base,
            extension: Cutaway::default(),
        }))
    };
    let view = commands
        .spawn((ShipView, Transform::default(), Visibility::default()))
        .id();

    for (block, mesh) in block_meshes(&layout.grid) {
        commands.spawn((
            Blocks(block),
            Mesh3d(meshes.add(mesh)),
            paint(plastic(block)),
            ChildOf(view),
        ));
    }

    // Ceiling lights: cockpit, corridor, the two side rooms and the hall.
    let lamp = meshes.add(Cuboid::new(1.0, 0.06, 0.4));
    let glow = paint(StandardMaterial {
        base_color: Color::WHITE,
        emissive: LinearRgba::rgb(4.0, 4.0, 3.6),
        ..default()
    });
    let ceiling = CEILING - 0.03;
    for (x, z) in [
        (0.25, -4.8),
        (0.25, -1.5),
        (-3.25, -1.2),
        (3.75, -1.2),
        (-2.25, 3.8),
        (2.75, 3.8),
    ] {
        commands.spawn((
            Mesh3d(lamp.clone()),
            glow.clone(),
            Transform::from_xyz(x, ceiling, z),
            ChildOf(view),
        ));
        commands.spawn((
            PointLight {
                intensity: 160_000.0,
                range: 9.0,
                color: Color::srgb(1.0, 0.95, 0.85),
                ..default()
            },
            Transform::from_xyz(x, ceiling - 0.7, z),
            ChildOf(view),
        ));
    }

    // The pilot's seat, facing the bow.
    let red = paint(shiny(Color::srgb(0.75, 0.12, 0.1)));
    for (size, centre) in [
        (Vec3::new(0.7, 0.14, 0.6), Vec3::new(0.0, 0.43, 0.05)),
        (Vec3::new(0.7, 0.8, 0.14), Vec3::new(0.0, 0.9, 0.38)),
        (Vec3::new(0.25, 0.36, 0.25), Vec3::new(0.0, 0.18, 0.05)),
    ] {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            red.clone(),
            Transform::from_translation(layout.seat + centre),
            ChildOf(view),
        ));
    }
}

/// Draws the blocks again when some are lost or put back.
fn show_damage(
    layout: Res<ShipLayout>,
    damage: Query<&Damage, Changed<Damage>>,
    mut drawn: Query<(&Blocks, &mut Mesh3d)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for damage in &damage {
        let mut new = block_meshes(&damage.apply_to(&layout));
        for (blocks, mut mesh) in &mut drawn {
            // Even with every block of a kind gone there has to be a mesh.
            let blocks = new
                .remove(&blocks.0)
                .unwrap_or_else(|| Cuboid::from_length(0.0).into());
            mesh.0 = meshes.add(blocks);
        }
    }
}

/// Flat colour with a soft shine: everything here is made of plastic.
pub fn shiny(color: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        perceptual_roughness: 0.4,
        reflectance: 0.45,
        ..default()
    }
}

fn plastic(block: Block) -> StandardMaterial {
    let color = match block {
        Block::Empty => Color::NONE,
        Block::Hull => Color::srgb(0.64, 0.65, 0.68),
        Block::Deck => Color::srgb(0.36, 0.4, 0.46),
        Block::Wall => Color::srgb(0.85, 0.82, 0.73),
        Block::Glass => Color::srgba(0.55, 0.8, 1.0, 0.12),
        Block::Crate => Color::srgb(0.76, 0.52, 0.22),
        Block::Console => Color::srgb(0.13, 0.4, 0.66),
        Block::Engine => Color::srgb(0.22, 0.23, 0.26),
        Block::Rock => Color::srgb(0.45, 0.4, 0.36),
        // Doors move, so `crate::devices` draws them.
        Block::Door => Color::NONE,
    };
    StandardMaterial {
        alpha_mode: if block == Block::Glass {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        },
        ..shiny(color)
    }
}

/// Two edges of a block face, ordered so that `u × v` points along the normal.
/// The other way round, the renderer shows the inside of every block.
fn face_edges(normal: Vec3) -> (Vec3, Vec3) {
    (normal.zxy() * normal.element_sum(), normal.yzx())
}

/// One mesh for each kind of block, with only the faces that can be seen.
fn block_meshes(grid: &Grid) -> HashMap<Block, Mesh> {
    #[derive(Default)]
    struct Faces {
        positions: Vec<Vec3>,
        normals: Vec<Vec3>,
        colors: Vec<[f32; 4]>,
        indices: Vec<u32>,
    }

    let mut faces: HashMap<Block, Faces> = default();
    for (cell, block) in grid.blocks() {
        for normal in [IVec3::X, IVec3::Y, IVec3::Z]
            .into_iter()
            .flat_map(|n| [n, -n])
        {
            let neighbour = grid.get(cell + normal);
            if !neighbour.is_see_through() || neighbour == block {
                continue;
            }
            let faces = faces.entry(block).or_default();
            let n = normal.as_vec3();
            let (u, v) = face_edges(n);
            let centre = (cell.as_vec3() + 0.5 + n / 2.0) * CELL;
            let first = faces.positions.len() as u32;
            for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                faces.positions.push(centre + (u * a + v * b) * CELL / 2.0);
                faces.normals.push(n);
            }
            // Faint one-metre panels, so that you can see yourself moving past them.
            let panel = cell.div_euclid(IVec3::splat(2)).element_sum().rem_euclid(2);
            let shade = if panel == 0 { 1.0 } else { 0.86 };
            faces.colors.extend([[shade, shade, shade, 1.0]; 4]);
            faces
                .indices
                .extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
        }
    }

    faces
        .into_iter()
        .map(|(block, faces)| {
            let mesh = Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::RENDER_WORLD,
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, faces.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, faces.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, faces.colors)
            .with_inserted_indices(Indices::U32(faces.indices));
            (block, mesh)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_faces_point_outwards() {
        for normal in [Vec3::X, Vec3::Y, Vec3::Z] {
            for normal in [normal, -normal] {
                let (u, v) = face_edges(normal);
                assert_eq!(u.cross(v), normal);
            }
        }
    }
}
