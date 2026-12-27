//! What is outside: a field of blocky asteroids to fly around.
//!
//! The field never changes, so the server and every client build the same one
//! from the same numbers and nothing about it is sent over the network.

use bevy::math::{DVec3, Quat, Vec3};

/// One asteroid: a stack of a few cuboids.
#[derive(Clone, Debug)]
pub struct Asteroid {
    pub position: DVec3,
    pub rotation: Quat,
    /// Centre and full size of each cuboid.
    pub lumps: Vec<(Vec3, Vec3)>,
}

/// The asteroids around the starting point.
pub fn asteroid_field() -> Vec<Asteroid> {
    let mut random = Random(0x5eed_cafe);
    (0..160)
        .map(|_| {
            let direction = loop {
                let v = Vec3::new(random.signed(), random.signed(), random.signed());
                if (0.1..=1.0).contains(&v.length()) {
                    break v.normalize();
                }
            };
            let position = direction * random.between(90.0, 700.0);
            let radius = random.between(3.0, 18.0);
            let lumps = (0..4)
                .map(|_| {
                    let offset = Vec3::new(random.signed(), random.signed(), random.signed());
                    let size = Vec3::new(
                        random.between(0.7, 1.5),
                        random.between(0.7, 1.5),
                        random.between(0.7, 1.5),
                    );
                    (offset * radius * 0.5, size * radius)
                })
                .collect();
            Asteroid {
                position: position.as_dvec3(),
                rotation: Quat::from_axis_angle(direction, random.between(0.0, 6.0)),
                lumps,
            }
        })
        .collect()
}

/// A small fixed generator (SplitMix64), so the field can't change when a
/// dependency does.
struct Random(u64);

impl Random {
    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + self.unit() * (high - low)
    }
}
