//! Draws the parts of the ship that do something: doors, vents and leaks.

use std::f32::consts::PI;

use bevy::prelude::*;
use spessman_net::protocol::{Door, ShipAir, Vent};
use spessman_ship::grid::{CELL, centre_of};
use spessman_ship::layout::{Doorway, ShipLayout};
use spessman_ship::vents::VentMode;

use crate::cutaway::{Cutaway, ShipMaterial};
use crate::ship_view::{ShipView, shiny};

/// How fast a door slides, in door widths per second. The same as on the server.
const DOOR_SPEED: f32 = 2.0;
/// How much of an open door still shows.
const LIP: f32 = 0.04;
/// Puffs of escaping air each second from a hole with full pressure behind it.
const PUFFS: f32 = 25.0;
const PUFF_SECONDS: f32 = 1.1;

/// One half of a sliding door.
#[derive(Component)]
struct Panel {
    door: u8,
    /// Where its middle is when the door is shut.
    shut: Vec3,
    /// From there to where it is when the door is open.
    travel: Vec3,
    openness: f32,
}

/// Shows whether it is safe to go through a door.
#[derive(Component)]
struct DoorLight(u8);

#[derive(Component)]
struct VentLight(u8);

/// A bit of air on its way out.
#[derive(Component)]
struct Puff {
    velocity: Vec3,
    age: f32,
}

/// Handles that are shared or swapped while playing.
#[derive(Resource)]
struct DeviceLook {
    green: MeshMaterial3d<ShipMaterial>,
    amber: MeshMaterial3d<ShipMaterial>,
    red: MeshMaterial3d<ShipMaterial>,
    puff: (Mesh3d, MeshMaterial3d<StandardMaterial>),
}

pub struct DevicesPlugin;

impl Plugin for DevicesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, build_devices).add_systems(
            Update,
            (
                slide_doors,
                set_lights,
                blow_puffs,
                move_puffs.after(blow_puffs),
            ),
        );
    }
}

fn build_devices(
    mut commands: Commands,
    layout: Res<ShipLayout>,
    view: Single<Entity, With<ShipView>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ShipMaterial>>,
    mut plain: ResMut<Assets<StandardMaterial>>,
) {
    let mut paint = |base| {
        MeshMaterial3d(materials.add(ShipMaterial {
            base,
            extension: Cutaway::default(),
        }))
    };
    let mut lamp = |r: f32, g: f32, b: f32| {
        paint(StandardMaterial {
            emissive: LinearRgba::rgb(r, g, b) * 3.0,
            ..shiny(Color::srgb(r, g, b))
        })
    };
    let look = DeviceLook {
        green: lamp(0.1, 0.9, 0.2),
        amber: lamp(1.0, 0.6, 0.05),
        red: lamp(1.0, 0.06, 0.04),
        puff: (
            Mesh3d(meshes.add(Cuboid::from_length(0.12))),
            MeshMaterial3d(plain.add(StandardMaterial {
                base_color: Color::srgba(0.85, 0.93, 1.0, 0.6),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                ..default()
            })),
        ),
    };
    let steel = paint(shiny(Color::srgb(0.9, 0.62, 0.12)));
    let grille = paint(shiny(Color::srgb(0.16, 0.17, 0.2)));

    for (number, doorway) in layout.doors.iter().enumerate() {
        let number = number as u8;
        let (along, through) = directions(doorway);
        let (min, max) = doorway.corners();
        let (centre, size) = ((min + max) / 2.0, max - min);
        let half = size.dot(along) / 2.0;
        let mesh = meshes.add(Cuboid::from_size(
            along * (half - 0.01) + Vec3::Y * size.y + through * 0.2,
        ));
        for side in [-1.0, 1.0] {
            let shut = centre + along * side * half / 2.0;
            commands.spawn((
                Panel {
                    door: number,
                    shut,
                    travel: along * side * (half - LIP),
                    openness: 1.0,
                },
                Mesh3d(mesh.clone()),
                steel.clone(),
                Transform::from_translation(shut + along * side * (half - LIP)),
                ChildOf(*view),
            ));
            // A light over the door on each side of the wall.
            commands.spawn((
                DoorLight(number),
                Mesh3d(meshes.add(Cuboid::from_size(
                    along * 0.5 + Vec3::Y * 0.12 + through * 0.06,
                ))),
                look.green.clone(),
                Transform::from_translation(
                    centre + Vec3::Y * (size.y / 2.0 + 0.2) + through * side * (CELL / 2.0 + 0.02),
                ),
                ChildOf(*view),
            ));
        }
    }

    for (number, &place) in layout.vents.iter().enumerate() {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(0.46, 0.05, 0.46))),
            grille.clone(),
            Transform::from_translation(place + Vec3::Y * 0.025),
            ChildOf(*view),
        ));
        for slot in [-0.12, 0.0, 0.12] {
            commands.spawn((
                VentLight(number as u8),
                Mesh3d(meshes.add(Cuboid::new(0.34, 0.02, 0.05))),
                look.green.clone(),
                Transform::from_translation(place + Vec3::new(0.0, 0.055, slot)),
                ChildOf(*view),
            ));
        }
    }
    commands.insert_resource(look);
}

/// Along the wall that a door is in, and through it.
fn directions(doorway: &Doorway) -> (Vec3, Vec3) {
    let size = doorway.max - doorway.min;
    if size.x > size.z {
        (Vec3::X, Vec3::Z)
    } else {
        (Vec3::Z, Vec3::X)
    }
}

fn slide_doors(
    time: Res<Time>,
    doors: Query<&Door>,
    mut panels: Query<(&mut Panel, &mut Transform)>,
) {
    let step = DOOR_SPEED * time.delta_secs();
    for (mut panel, mut transform) in &mut panels {
        let Some(door) = doors.iter().find(|door| door.number == panel.door) else {
            continue;
        };
        let target = f32::from(u8::from(door.open));
        if panel.openness != target {
            panel.openness += (target - panel.openness).clamp(-step, step);
            transform.translation = panel.shut + panel.travel * panel.openness;
        }
    }
}

fn set_lights(
    look: Res<DeviceLook>,
    doors: Query<&Door, Changed<Door>>,
    vents: Query<&Vent, Changed<Vent>>,
    mut door_lights: Query<(&DoorLight, &mut MeshMaterial3d<ShipMaterial>), Without<VentLight>>,
    mut vent_lights: Query<(&VentLight, &mut MeshMaterial3d<ShipMaterial>)>,
) {
    for door in &doors {
        let color = if door.warning { &look.red } else { &look.green };
        for (_, mut light) in door_lights
            .iter_mut()
            .filter(|(light, _)| light.0 == door.number)
        {
            *light = color.clone();
        }
    }
    for vent in &vents {
        let color = match vent.mode {
            VentMode::Auto => &look.green,
            VentMode::Refilling => &look.amber,
            VentMode::Shut => &look.red,
        };
        for (_, mut light) in vent_lights
            .iter_mut()
            .filter(|(light, _)| light.0 == vent.number)
        {
            *light = color.clone();
        }
    }
}

/// Makes escaping air visible, and air from a vent that is refilling a room.
fn blow_puffs(
    time: Res<Time>,
    layout: Res<ShipLayout>,
    look: Res<DeviceLook>,
    view: Single<Entity, With<ShipView>>,
    ship: Query<&ShipAir>,
    vents: Query<&Vent>,
    mut commands: Commands,
) {
    let scatter = || Vec3::from_array(std::array::from_fn(|_| rand::random::<f32>() - 0.5));
    let mut blow = |from: Vec3, way: Vec3, strength: f32| {
        if rand::random::<f32>() < PUFFS * strength * time.delta_secs() {
            commands.spawn((
                Puff {
                    velocity: way * 5.0 + scatter() * 1.5,
                    age: 0.0,
                },
                look.puff.clone(),
                Transform::from_translation(from + scatter() * CELL * 0.8),
                ChildOf(*view),
            ));
        }
    };
    for leak in ship.iter().flat_map(|air| &air.leaks) {
        let way = leak.outwards.as_vec3();
        blow(
            centre_of(leak.cell) - way * 0.8,
            way,
            leak.strength.max(0.1),
        );
    }
    for vent in &vents {
        if vent.mode == VentMode::Refilling {
            blow(layout.vents[usize::from(vent.number)], Vec3::Y * 0.4, 0.6);
        }
    }
}

fn move_puffs(
    time: Res<Time>,
    mut puffs: Query<(Entity, &mut Puff, &mut Transform)>,
    mut commands: Commands,
) {
    for (entity, mut puff, mut transform) in &mut puffs {
        puff.age += time.delta_secs();
        if puff.age > PUFF_SECONDS {
            commands.entity(entity).despawn();
            continue;
        }
        transform.translation += puff.velocity * time.delta_secs();
        transform.scale = Vec3::splat((puff.age / PUFF_SECONDS * PI).sin().max(0.05) * 1.4);
    }
}
