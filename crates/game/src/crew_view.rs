//! Draws the crew: six stiff plastic blocks each, and a face.

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::transform::TransformSystems;
use spessman_crew::{HEIGHT, WALK_SPEED};
use spessman_net::client::{DrawSystems, LocalCrew};
use spessman_net::protocol::{CrewState, PlayerNumber, Vitals};

use crate::camera::Orbit;
use crate::ship_view::{ShipView, shiny};

/// Edge of the unit the bodies are built from: heads aside, limbs are 1×2×1
/// and the torso is 2×2×1.
const UNIT: f32 = 0.36;
const HIP: f32 = UNIT * 2.0;
const SHOULDER: f32 = UNIT * 4.0;
/// How far a body sinks when it sits, so that it rests on the seat.
const SEAT_DROP: f32 = 0.22;

const SHIRTS: [Color; 8] = [
    Color::srgb(0.05, 0.41, 0.67),
    Color::srgb(0.77, 0.16, 0.11),
    Color::srgb(0.16, 0.5, 0.28),
    Color::srgb(0.85, 0.52, 0.25),
    Color::srgb(0.42, 0.2, 0.48),
    Color::srgb(0.0, 0.56, 0.61),
    Color::srgb(0.91, 0.73, 0.78),
    Color::srgb(0.11, 0.16, 0.21),
];

/// The drawn body of a crew member.
#[derive(Component)]
struct Puppet {
    of: Entity,
    /// How far through a stride they are, in radians.
    stride: f32,
}

/// A limb that swings about its top end.
#[derive(Component, Clone, Copy)]
struct Limb {
    arm: bool,
    /// +1 for the right side, -1 for the left.
    side: f32,
}

/// The picture on somebody's head.
#[derive(Component)]
struct Face {
    of: Entity,
    mood: Mood,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mood {
    Well,
    Struggling,
    OutCold,
}

impl Mood {
    fn of(vitals: Option<&Vitals>) -> Self {
        match vitals {
            Some(vitals) if !vitals.awake => Self::OutCold,
            Some(vitals) if vitals.awareness < 0.8 => Self::Struggling,
            _ => Self::Well,
        }
    }
}

pub struct CrewViewPlugin;

impl Plugin for CrewViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (add_puppets, remove_puppets, change_faces))
            .add_systems(
                PostUpdate,
                (pose_puppets, hide_own_puppet)
                    .in_set(DrawSystems)
                    .before(TransformSystems::Propagate),
            );
    }
}

fn add_puppets(
    mut commands: Commands,
    crew: Query<(Entity, &PlayerNumber), With<CrewState>>,
    puppets: Query<&Puppet>,
    ship: Single<Entity, With<ShipView>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    for (entity, number) in &crew {
        if puppets.iter().any(|puppet| puppet.of == entity) {
            continue;
        }
        let mut block = |size: Vec3| Mesh3d(meshes.add(Cuboid::from_size(size)));
        let torso = block(Vec3::new(2.0, 2.0, 1.0) * UNIT);
        let limb = block(Vec3::new(0.98, 2.0, 0.98) * UNIT);
        let head = block(Vec3::new(1.2, 1.0, 1.2) * UNIT);
        let face = Mesh3d(meshes.add(Rectangle::from_length(UNIT)));

        let mut paint = |color| MeshMaterial3d(materials.add(shiny(color)));
        let shirt = paint(SHIRTS[usize::from(number.0) % SHIRTS.len()]);
        let skin = paint(Color::srgb(0.96, 0.8, 0.19));
        let trousers = paint(Color::srgb(0.64, 0.74, 0.28));
        let smile = MeshMaterial3d(materials.add(StandardMaterial {
            base_color_texture: Some(images.add(draw_face(Mood::Well))),
            alpha_mode: AlphaMode::Mask(0.5),
            ..shiny(Color::WHITE)
        }));

        let puppet = commands
            .spawn((
                Puppet {
                    of: entity,
                    stride: 0.0,
                },
                Transform::default(),
                Visibility::default(),
                ChildOf(*ship),
            ))
            .id();
        commands.spawn((
            torso,
            shirt,
            Transform::from_xyz(0.0, 3.0 * UNIT, 0.0),
            ChildOf(puppet),
        ));
        commands
            .spawn((
                head,
                skin.clone(),
                Transform::from_xyz(0.0, 4.5 * UNIT, 0.0),
                ChildOf(puppet),
            ))
            .with_child((
                Face {
                    of: entity,
                    mood: Mood::Well,
                },
                face,
                smile,
                Transform::from_xyz(0.0, 0.0, -0.6 * UNIT - 0.002)
                    .with_rotation(Quat::from_rotation_y(PI)),
            ));
        for side in [-1.0, 1.0] {
            for arm in [true, false] {
                let pivot = if arm {
                    Vec3::new(side * 1.5 * UNIT, SHOULDER, 0.0)
                } else {
                    Vec3::new(side * 0.5 * UNIT, HIP, 0.0)
                };
                commands
                    .spawn((
                        Limb { arm, side },
                        Transform::from_translation(pivot),
                        Visibility::default(),
                        ChildOf(puppet),
                    ))
                    .with_child((
                        limb.clone(),
                        if arm { skin.clone() } else { trousers.clone() },
                        Transform::from_xyz(0.0, -UNIT, 0.0),
                    ));
            }
        }
    }
}

fn remove_puppets(
    mut commands: Commands,
    puppets: Query<(Entity, &Puppet)>,
    crew: Query<(), With<CrewState>>,
) {
    for (entity, puppet) in &puppets {
        if !crew.contains(puppet.of) {
            commands.entity(entity).despawn();
        }
    }
}

fn change_faces(
    crew: Query<Option<&Vitals>, With<CrewState>>,
    mut faces: Query<(&mut Face, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    for (mut face, material) in &mut faces {
        let mood = Mood::of(crew.get(face.of).ok().flatten());
        if face.mood != mood
            && let Some(mut material) = materials.get_mut(&material.0)
        {
            material.base_color_texture = Some(images.add(draw_face(mood)));
            face.mood = mood;
        }
    }
}

fn pose_puppets(
    time: Res<Time>,
    crew: Query<&CrewState>,
    mut puppets: Query<(&mut Puppet, &mut Transform, &Children), Without<Limb>>,
    mut limbs: Query<(&Limb, &mut Transform)>,
) {
    for (mut puppet, mut transform, children) in &mut puppets {
        let Ok(state) = crew.get(puppet.of) else {
            continue;
        };
        let drop = if state.seated { SEAT_DROP } else { 0.0 };
        transform.translation = state.position - Vec3::Y * drop;
        transform.rotation = Quat::from_rotation_y(if state.seated { 0.0 } else { state.yaw });
        if state.down {
            // Flat on their back, with the middle of the body where they stood.
            let shift = transform.rotation * Vec3::new(0.0, UNIT / 2.0, -HEIGHT / 2.0);
            transform.translation += shift;
            transform.rotation *= Quat::from_rotation_x(FRAC_PI_2);
        }

        let speed = state.velocity.xz().length();
        puppet.stride += speed * time.delta_secs() * 2.4;
        let on_feet = state.on_deck || state.down;
        let swing = puppet.stride.sin() * (speed / WALK_SPEED).min(1.0) * 0.9;

        let mut limbs = limbs.iter_many_mut(children);
        while let Some(child) = limbs.fetch_next() {
            // The torso and head are children too, and they don't swing.
            let Ok((limb, mut joint)) = child else {
                continue;
            };
            let angle = match (state.seated, on_feet, limb.arm) {
                (true, _, true) => FRAC_PI_2 * 0.7,
                (true, _, false) => FRAC_PI_2,
                (false, false, true) => PI,
                (false, false, false) => 0.0,
                (false, true, true) => swing * limb.side,
                (false, true, false) => -swing * limb.side,
            };
            joint.rotation = Quat::from_rotation_x(angle);
        }
    }
}

/// In first person the player sees out of their own head.
fn hide_own_puppet(
    orbit: Res<Orbit>,
    own: Option<Single<Entity, LocalCrew>>,
    mut puppets: Query<(&Puppet, &mut Visibility)>,
) {
    let own = own.map(|own| *own);
    for (puppet, mut visibility) in &mut puppets {
        let hidden = own == Some(puppet.of) && orbit.is_first_person();
        visibility.set_if_neq(if hidden {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

/// Two eyes and a mouth on a clear background.
fn draw_face(mood: Mood) -> Image {
    const SIZE: u32 = 64;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / SIZE as f32 - 0.5;
            let eye = Vec2::new((p.x.abs() - 0.16) / 0.055, (p.y + 0.12) / 0.11).length() < 1.0;
            let ring = (p - Vec2::new(0.0, -0.02)).length();
            let smile = (0.26..0.32).contains(&ring) && p.y > 0.1;

            // An X for each eye.
            let from_eye = Vec2::new(p.x.abs() - 0.16, p.y + 0.12).abs();
            let cross = (from_eye.x - from_eye.y).abs() < 0.035 && from_eye.max_element() < 0.1;
            let gasp = Vec2::new(p.x / 0.09, (p.y - 0.2) / 0.11).length() < 1.0;
            let flat = p.x.abs() < 0.16 && (p.y - 0.2).abs() < 0.025;

            let inked = match mood {
                Mood::Well => eye || smile,
                Mood::Struggling => eye || gasp,
                Mood::OutCold => cross || flat,
            };
            pixels.extend([20, 20, 20, if inked { 255 } else { 0 }]);
        }
    }
    Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}
